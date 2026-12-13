"""Persistent phase palettes for the pinned controller's ring renderer."""

from pathlib import Path
import re
import sqlite3

import em_device
import em_scenes


PHASES = ("listening", "thinking", "speaking", "complete", "error")
HEX = re.compile(r"#[0-9a-fA-F]{6}")


def palette(value):
    if (not isinstance(value, list) or len(value) not in (1, em_scenes.NUM_LEDS)
            or any(not isinstance(color, str) or not HEX.fullmatch(color) for color in value)):
        raise ValueError(f"Choose one color or {em_scenes.NUM_LEDS} LED colors.")
    return [color.lower() for color in value]


def rgb(colors):
    return [[int(color[index:index + 2], 16) for index in (1, 3, 5)] for color in colors]


class Profiles:
    def __init__(self, path: Path):
        path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
        self.path = path
        with sqlite3.connect(path) as db:
            db.execute("""CREATE TABLE IF NOT EXISTS palettes (
                device TEXT NOT NULL, phase TEXT NOT NULL, colors TEXT NOT NULL,
                PRIMARY KEY (device, phase))""")
            self.entries = {(device, phase): colors.split()
                            for device, phase, colors in db.execute("SELECT * FROM palettes")}

    def get(self, device, phase):
        return self.entries.get((device, phase))

    def write(self, device, phase, colors):
        with sqlite3.connect(self.path) as db:
            if colors is None:
                db.execute("DELETE FROM palettes WHERE device = ? AND phase = ?", (device, phase))
            else:
                db.execute("INSERT OR REPLACE INTO palettes VALUES (?, ?, ?)",
                           (device, phase, " ".join(colors)))


def default_palettes(scene):
    colors = {
        "listening": scene["listening_anim"]["colors"],
        "thinking": (scene["spin_anim"]["colors"][:1] if scene["spin_anim"]["pattern"] == "spin"
                     else scene["spin_anim"]["colors"]),
        "speaking": scene["meter_anim"]["colors"],
        "complete": [[0, 0, 0]],
        "error": scene["error_anim"]["colors"],
    }
    return {phase: ["#" + bytes(color).hex() for color in palette]
            for phase, palette in colors.items()}


def render(base, profiles, device):
    scene = base.copy()
    listening = profiles.get(device, "listening")
    if listening:
        colors = rgb(listening)
        scene["listening_anim"] = {**base["listening_anim"], "colors": colors}
        scene["listening"] = [
            dict(zip(("id", "r", "g", "b"), (index, *colors[index % len(colors)])))
            for index in range(em_scenes.NUM_LEDS)
        ]
    thinking = profiles.get(device, "thinking")
    if thinking:
        colors = rgb(thinking)
        scene["spin_anim"] = {**base["spin_anim"], "pattern": "rotate", "colors": colors}
        if len(colors) == 1:
            head = colors[0]
            trail = [channel // 3 for channel in head]
            scene["spin_anim"].update(pattern="spin", colors=[head, trail])
    for phase, animation in (("speaking", "meter_anim"), ("error", "error_anim"),
                             ("error", "nospeech_anim"), ("complete", "done_anim")):
        colors = profiles.get(device, phase)
        if colors:
            scene[animation] = {**base[animation], "colors": rgb(colors)}
    return scene


def install(profiles, selected, leds):
    class DashboardDevice(em_device.Device):
        @property
        def led_scene(self):
            if selected(self.device_id):
                return render(self._base_led_scene, profiles, self.device_id)
            return self._base_led_scene

        @led_scene.setter
        def led_scene(self, scene):
            self._base_led_scene = scene

    upstream_end = leds.leds_turn_end

    async def turn_end(device):
        if (selected(device.device_id) and device.led_anim_capable
                and device.last_turn_outcome == "ok" and not device.barge_detected
                and profiles.get(device.device_id, "complete")):
            device.last_turn_outcome = None
            await device.send_led_anim(device.led_scene["done_anim"])
        else:
            await upstream_end(device)

    em_device.Device = DashboardDevice
    leds.leds_turn_end = turn_end
