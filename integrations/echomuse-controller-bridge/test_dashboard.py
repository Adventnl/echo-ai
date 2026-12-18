import asyncio
import json
import os
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
from types import SimpleNamespace
import unittest
from unittest.mock import AsyncMock, patch

from aiohttp.test_utils import TestClient, TestServer
from websockets.protocol import State

from launch import checked_controller


class DashboardTests(unittest.IsolatedAsyncioTestCase):
    async def asyncSetUp(self):
        checkout = Path(os.environ.get("ECHO_AI_TEST_CONTROLLER", "~/Developer/EchoMuse")).expanduser()
        sys.path.insert(0, str(checked_controller(checkout)))
        self.addCleanup(sys.path.pop, 0)
        import dashboard
        import em_auth
        import em_db
        import em_state
        import ring

        directory = self.enterContext(TemporaryDirectory())
        em_db.init(str(Path(directory) / "controller.db"))
        self.addCleanup(em_db.close)
        em_db.register_new_device("dot", "192.0.2.1", "test")
        em_db.approve_device("dot", "Test Dot")
        for name, role in (("operator", "admin"), ("viewer", "readonly")):
            em_db.create_user(name, em_auth.hash_password("fixture-only-password"), role)
        self.path = Path(directory) / "ring.sqlite3"
        self.ring = ring
        self.dot = SimpleNamespace(
            led_anim_capable=True, control_ws=SimpleNamespace(state=State.OPEN, send=AsyncMock()),
            voice_lock=asyncio.Lock(), muted=False, speaking=False, timer_alarm_ringing=False,
        )
        self.enterContext(patch.dict(em_state.devices, {"dot": self.dot}, clear=True))
        self.enterContext(patch.object(dashboard.em_api, "create_app", dashboard.em_api.create_app))
        dashboard.install(ring.Profiles(self.path), SimpleNamespace(), "http://127.0.0.1:1/health",
                          "mock", lambda key: key == "dot")
        self.client = TestClient(TestServer(await dashboard.em_api.create_app()))
        await self.client.start_server()
        self.addAsyncCleanup(self.client.close)

    async def authorize(self, user):
        response = await self.client.post("/api/auth/login", json={
            "username": user, "password": "fixture-only-password",
        })
        self.assertEqual(response.status, 200)
        return {"Authorization": f"Bearer {(await response.json())['token']}"}

    async def test_palette_is_validated_saved_and_reset_by_admin_only(self):
        url = "/api/echo/dot/ring/listening"
        data = {"colors": ["#aabbcc"] * 12}
        self.assertEqual((await self.client.put(url, json=data)).status, 401)
        viewer = await self.authorize("viewer")
        self.assertEqual((await self.client.put(url, headers=viewer, json=data)).status, 403)
        admin = await self.authorize("operator")
        self.assertEqual((await self.client.put(url, headers=admin, json={"colors": ["red"]})).status, 400)
        self.assertEqual((await self.client.put(url, headers=admin, json=data)).status, 200)
        profile = await self.client.get("/api/echo/dot/ring", headers=viewer)
        self.assertEqual((await profile.json())["phases"]["listening"], data["colors"])
        profiles = self.ring.Profiles(self.path)
        self.assertEqual(profiles.get("dot", "listening"), data["colors"])
        base = self.ring.em_scenes.resolve({})
        scene = self.ring.render(base, profiles, "dot")
        self.assertEqual(scene["listening_anim"]["colors"], [[170, 187, 204]] * 12)
        self.assertEqual(scene["meter_anim"], base["meter_anim"])
        self.assertEqual((await self.client.put(url, headers=admin, json={"colors": None})).status, 200)
        self.assertIsNone(self.ring.Profiles(self.path).get("dot", "listening"))

    async def test_dashboard_serves_the_fleet_view_and_reports_config_categories(self):
        page = await self.client.get("/echo")
        self.assertEqual(page.status, 200)
        self.assertIn("Total devices", await page.text())
        self.assertEqual((await self.client.get("/echo-assets/inter-latin.woff2")).status, 200)
        self.assertEqual((await self.client.get("/api/echo/status")).status, 401)
        viewer = await self.authorize("viewer")
        with patch("dashboard.em_state.devices", {}):
            status = await self.client.get("/api/echo/status", headers=viewer)
        sections = (await status.json())["echoMuseSections"]
        self.assertEqual(sections["playback"]["label"], "Playback")
        self.assertIn("owwThreshold", sections["wakeword"]["keys"])

    async def test_preview_expires_and_cannot_interrupt_voice(self):
        admin = await self.authorize("operator")
        url = "/api/echo/dot/preview"
        data = {"colors": ["#aabbcc"]}
        async with self.dot.voice_lock:
            self.assertEqual((await self.client.post(url, headers=admin, json=data)).status, 409)
        self.dot.control_ws.send.assert_not_awaited()
        self.assertEqual((await self.client.post(url, headers=admin, json=data)).status, 200)
        message = json.loads(self.dot.control_ws.send.await_args.args[0])
        self.assertEqual(message, {"type": "led_anim", "anim": {
            "pattern": "solid", "colors": [[170, 187, 204]], "ttlSec": 3,
        }})


    async def test_volume_rejects_values_outside_the_device_range(self):
        admin = await self.authorize("operator")
        url = "/api/echo/dot/volume"
        for percent in (-1, 101, True):
            with self.subTest(percent=percent):
                response = await self.client.put(url, headers=admin, json={"percent": percent})
                self.assertEqual(response.status, 400)
        self.dot.control_ws.send.assert_not_awaited()
        response = await self.client.put(url, headers=admin, json={"percent": 100})
        self.assertEqual(response.status, 200)
        message = json.loads(self.dot.control_ws.send.await_args.args[0])
        self.assertEqual(message, {"type": "volume_set", "level": 127})
