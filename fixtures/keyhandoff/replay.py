"""Replay and compare the Code Sheet on an isolated X11 display."""

import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time

from PIL import Image, ImageChops, ImageStat


def command(*args):
    subprocess.run(args, check=True, timeout=5, stdout=subprocess.DEVNULL)


def wait_for(read, seconds=8):
    until = time.monotonic() + seconds
    while time.monotonic() < until:
        result = read()
        if result:
            return result
        time.sleep(0.08)
    raise TimeoutError("Code Sheet did not reach the expected X11 state")


def capture(window, path):
    xwd = subprocess.check_output(["xwd", "-silent", "-id", window], timeout=5)
    subprocess.run(["convert", "xwd:-", path], input=xwd, timeout=5, check=True)
    with Image.open(path) as image:
        return image.convert("RGB")


def active_window(app):
    if app.poll() is not None:
        raise RuntimeError(f"Code Sheet exited early with {app.returncode}")
    result = subprocess.run(
        ["xdotool", "search", "--onlyvisible", "--pid", str(app.pid)],
        capture_output=True, text=True, timeout=5,
    )
    return next(iter(result.stdout.splitlines()), None)


def ready_frame(window, path):
    image = capture(window, path)
    assert image.size == (400, 552), image.size
    return image if image.getpixel((40, 75))[0] > 150 and image.getpixel((390, 20))[0] > 9 else None


def clip_read():
    return subprocess.run(
        ["xclip", "-selection", "clipboard", "-out"], capture_output=True,
        text=True, timeout=3, check=False,
    ).stdout


def replay(executable, output):
    with tempfile.TemporaryDirectory() as cwd:
        env = os.environ.copy()
        env.pop("WAYLAND_DISPLAY", None)
        with (output / "native.log").open("w") as log, subprocess.Popen(
            [executable], cwd=cwd, env=env, stdout=log, stderr=subprocess.STDOUT,
        ) as app:
            try:
                window = wait_for(lambda: active_window(app))
                command("xdotool", "windowactivate", "--sync", window)
                command("xdotool", "mousemove", "--window", window, "1", "550")
                ready = wait_for(lambda: ready_frame(window, output / "native.png"))
                geometry = subprocess.check_output(["xwininfo", "-id", window], text=True)
                assert [int(s) for s in re.findall(r"(?:Width|Height): (\d+)", geometry)] == [400, 552]
                command("xdotool", "mousemove", "--window", window, "200", "239")
                wait_for(lambda: (
                    capture(window, output / "native-hover.png").getpixel((315, 220))[0]
                    > ready.getpixel((315, 220))[0] + 15
                ))
                command("xdotool", "mousemove", "--window", window, "1", "550")
                command("xdotool", "key", "Tab")
                wait_for(lambda: capture(window, output / "native-focus.png").getpixel((315, 220))[0] > 150)
                command("xdotool", "key", "Return")
                assert wait_for(clip_read) == "keyhandoff run -- python app.py"
                icon = (337, 230, 352, 246)
                with Image.open(output / "browser-copied.png") as browser:
                    expected_check = browser.convert("RGB").crop(icon)
                wait_for(lambda: max(ImageStat.Stat(ImageChops.difference(
                    expected_check, capture(window, output / "native-copied.png").crop(icon),
                )).mean) < 5)
                command("xdotool", "key", "Tab")
                wait_for(lambda: capture(window, output / "native-done-focus.png").getpixel((315, 492))[0] > 150)
                command("xdotool", "key", "space")
                assert app.wait(timeout=5) == 0
            finally:
                if app.poll() is None:
                    app.terminate()


def border_bounds(image, rounded):
    # Find each long horizontal and vertical stroke from the real framebuffer.
    # Sampling through the middle avoids corner anti-aliasing.
    x, y, width, height = rounded

    def near(axis, expected, fixed, outside):
        def contrast(pixel):
            def sample(value):
                return max(image.getpixel((value, fixed) if axis == 0 else (fixed, value)))
            return sample(pixel) - sample(pixel + outside)

        candidates = range(expected - 2, expected + 3)
        pixel = max(candidates, key=contrast)
        assert contrast(pixel) >= 9, (axis, expected, fixed, contrast(pixel))
        return pixel

    x_mid, y_mid = x + width // 2, y + height // 2
    if x == 71 and width == 294:
        # The command is longer than its blank middle. Sample beyond its glyphs.
        x_mid = 315
    left = near(0, x, y_mid, -1)
    right = near(0, x + width - 1, y_mid, 1)
    top = near(1, y, x_mid, -1)
    bottom = near(1, y + height - 1, x_mid, 1)
    return [left, top, right + 1 - left, bottom + 1 - top]


def compare(output):
    browser = Image.open(output / "browser.png").convert("RGB")
    native = Image.open(output / "native.png").convert("RGB")
    assert browser.size == native.size == (400, 552)
    diff = ImageChops.difference(browser, native)
    error = max(ImageStat.Stat(diff).mean)
    assert error <= 4.5, error
    bounds = json.loads((output / "browser-bounds.json").read_text())
    measured = {}
    for label in ("first", "second", "third", "copy", "done"):
        browser_edges = border_bounds(browser, [round(value) for value in bounds[label]])
        native_edges = border_bounds(native, browser_edges)
        assert max(abs(a - b) for a, b in zip(native_edges, browser_edges)) <= 2, (
            label, native_edges, browser_edges,
        )
        measured[label] = {"browser": browser_edges, "native": native_edges}
    for point in ((390, 20), (39, 78), (55, 77), (342, 108), (342, 136), (320, 237)):
        assert max(diff.getpixel(point)) <= 3, (point, diff.getpixel(point))
    browser_hover = Image.open(output / "browser-hover.png").convert("RGB")
    native_hover = Image.open(output / "native-hover.png").convert("RGB")
    assert max(abs(a - b) for a, b in zip(
        browser_hover.getpixel((315, measured["copy"]["browser"][1])),
        native_hover.getpixel((315, measured["copy"]["native"][1])),
    )) <= 3
    comparison = Image.new("RGB", (800, 552))
    comparison.paste(browser, (0, 0))
    comparison.paste(native, (400, 0))
    comparison.save(output / "comparison.png")
    report = {"max_mean_rgb_error": error, "border_bounds": measured}
    (output / "comparison.json").write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps(report, indent=2))
    print("Native pixels, border bounds, hover, keyboard copy, visible checkmark and Done verified.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    with subprocess.Popen(["openbox", "--sm-disable"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL) as wm:
        try:
            replay(args.executable.resolve(), args.output.resolve())
            compare(args.output.resolve())
        finally:
            if wm.poll() is None:
                wm.terminate()
