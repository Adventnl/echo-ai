"""Serve Echo AI controls within the controller's existing auth boundary."""

import asyncio
import json
from pathlib import Path

from aiohttp import ClientError, ClientSession, ClientTimeout, web

import em_api
import em_auth
from em_config_sections import SECTIONS
import em_db
import em_http
import em_scenes
import em_state
import em_volume
from websockets.exceptions import ConnectionClosed
from websockets.protocol import State

from ring import PHASES, default_palettes, palette, rgb


ASSETS = Path(__file__).resolve().parents[2] / "apps/dashboard"


def install(profiles, backend, health_url, mode, selected):
    upstream = em_api.create_app
    writes = asyncio.Lock()

    async def page(_request):
        # xterm generates instance styles for character geometry and its theme.
        return web.FileResponse(ASSETS / "index.html", headers={
            "Content-Security-Policy": (
                "default-src 'self'; style-src 'self' 'unsafe-inline'; frame-ancestors 'none'"
            ),
        })

    @em_auth.require_auth
    async def status(_request):
        online = False
        try:
            async with ClientSession(timeout=ClientTimeout(total=0.75)) as session:
                async with session.get(health_url, allow_redirects=False) as result:
                    online = result.status == 200
        except (ClientError, TimeoutError):
            pass
        return em_http.ok({
            "core": online, "mode": mode, "echoMuseSections": SECTIONS,
            "audio": {key: backend.can_serve(device) for key, device in em_state.devices.items()
                      if selected(key)},
            "wakeModels": {key: device.oww_model for key, device in em_state.devices.items()},
        })

    @em_auth.require_auth
    async def get_ring(request):
        key = request.match_info["id"]
        device = em_state.devices.get(key)
        config = await asyncio.to_thread(em_db.get_effective_device_config, key)
        return em_http.ok({
            "defaults": default_palettes(em_scenes.resolve(config)),
            "phases": {phase: profiles.get(key, phase) for phase in PHASES},
            "count": em_scenes.NUM_LEDS,
            "supported": selected(key) and (device is None or device.led_anim_capable),
        })

    @em_auth.require_admin
    async def put_ring(request):
        key, phase = request.match_info["id"], request.match_info["phase"]
        row = await asyncio.to_thread(em_db.get_device, key)
        if not row or not row["approved"] or not selected(key) or phase not in PHASES:
            return em_http.error("ring_unavailable", "Ring settings are unavailable.", 404)
        body = await em_http.json_body(request)
        if not isinstance(body, dict) or "colors" not in body:
            return em_http.error("invalid_palette", "Provide a color palette.", 400)
        try:
            colors = None if body["colors"] is None else palette(body["colors"])
        except ValueError as error:
            return em_http.error("invalid_palette", str(error), 400)
        async with writes:
            save = asyncio.create_task(asyncio.to_thread(profiles.write, key, phase, colors))
            try:
                await asyncio.shield(save)
            finally:
                await save
                if colors is None:
                    profiles.entries.pop((key, phase), None)
                else:
                    profiles.entries[(key, phase)] = colors
        return em_http.ok({"colors": colors})

    @em_auth.require_admin
    async def preview(request):
        key = request.match_info["id"]
        if not selected(key):
            return em_http.error("ring_unavailable", "Ring settings are unavailable.", 404)
        device = em_state.devices.get(key)
        if not device or device.control_ws.state != State.OPEN:
            return em_http.error("device_offline", "Reconnect the Echo to preview its ring.", 409)
        if not device.led_anim_capable:
            return em_http.error("ring_unsupported", "This firmware lacks ring previews.", 409)
        if device.voice_lock.locked() or device.muted or device.speaking or device.timer_alarm_ringing:
            return em_http.error("device_busy", "Wait for the Echo to be idle and unmuted.", 409)
        body = await em_http.json_body(request)
        try:
            colors = rgb(palette(body.get("colors") if isinstance(body, dict) else None))
        except ValueError as error:
            return em_http.error("invalid_palette", str(error), 400)
        try:
            async with asyncio.timeout(1):
                await device.control_ws.send(json.dumps({
                    "type": "led_anim", "anim": {"pattern": "solid", "colors": colors, "ttlSec": 3},
                }))
        except (ConnectionClosed, TimeoutError):
            return em_http.error("preview_failed", "The Echo link dropped. Try again.", 409)
        return em_http.ok({"seconds": 3})

    @em_auth.require_admin
    async def volume(request):
        device = em_state.devices.get(request.match_info["id"])
        if not device or device.control_ws.state != State.OPEN:
            return em_http.error("device_offline", "Reconnect the Echo to change volume.", 409)
        body = await em_http.json_body(request)
        percent = body.get("percent") if isinstance(body, dict) else None
        if type(percent) is not int or not 0 <= percent <= 100:
            return em_http.error("invalid_volume", "Choose a volume from 0 to 100%.", 400)
        level = em_volume.ha_volume_to_device(percent / 100)
        try:
            async with asyncio.timeout(1):
                await device.control_ws.send(json.dumps({"type": "volume_set", "level": level}))
        except (ConnectionClosed, TimeoutError):
            return em_http.error("volume_failed", "The Echo link dropped. Try again.", 409)
        return em_http.ok({})

    async def create_app():
        app = await upstream()
        app.router.add_get("/echo", page)
        app.router.add_static("/echo-assets", ASSETS)
        app.router.add_get("/api/echo/status", status)
        app.router.add_get("/api/echo/{id}/ring", get_ring)
        app.router.add_put("/api/echo/{id}/ring/{phase}", put_ring)
        app.router.add_post("/api/echo/{id}/preview", preview)
        app.router.add_put("/api/echo/{id}/volume", volume)
        return app

    em_api.create_app = create_app
