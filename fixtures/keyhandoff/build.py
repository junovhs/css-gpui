"""Compile the exported CodeSheet using the strict HTML/CSS generator."""

import argparse
import fcntl
import json
from pathlib import Path
import re
import shutil
import subprocess
import tempfile


FIXTURE = Path(__file__).resolve().parent
ROOT = FIXTURE.parents[1]
CARGO = ("cargo", "+1.95.0")


def materialize(component, copy_icon, sheet_wash, pearl_wash):
    # These decorative SVGs preserve the original CSS gradients at the
    # fixture's fixed viewport. The React export stays available for audit.
    sheet_start = '<div class="sheet">'
    if component.count(sheet_start) != 1:
        raise ValueError("the export must contain one CodeSheet")
    component = component.replace(sheet_start, sheet_start + "\n" + sheet_wash)
    component, badges = re.subn(
        r'(<span class="pic-n">)([123])',
        lambda match: f"{match[1]}{pearl_wash}{match[2]}", component,
    )
    if badges != 3:
        raise ValueError("the export must contain the three step badges")

    controls = list(re.finditer(r'<button class="([^"]+)"[^>]*>(.*?)</button>', component))
    if [match[1] for match in controls] != ["cmd mono", "btn secondary"]:
        raise ValueError("the export must have Copy and Done buttons in that order")
    copy_button = controls[0]
    copy_markup = re.search(r'<svg [^>]*class="lucide lucide-copy"[^>]*>.*?</svg>', copy_button[2])
    command = re.match(r'<span>([^<]+)</span>', copy_button[2])
    if copy_markup is None or command is None:
        raise ValueError("the export must contain the copy button and its Lucide icon")
    start, end = (copy_button.start(2) + offset for offset in copy_markup.span())
    copied = component[:start] + copy_icon + component[end:]
    return component, copied, command[1]


def build(tools):
    shared = ROOT / "target" / "toolbar"
    output = ROOT / "target" / "keyhandoff"
    shared.mkdir(parents=True, exist_ok=True)
    output.mkdir(parents=True, exist_ok=True)
    with (shared / ".build.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        with tempfile.TemporaryDirectory(prefix="host-", dir=output) as directory:
            build_locked(tools, shared, output, Path(directory))


def build_locked(tools, shared, output, host):
    sources = host / "src"
    sources.mkdir()
    for file in ("Cargo.toml", "Cargo.lock", "src/main.rs"):
        origin = FIXTURE / "native" if file == "src/main.rs" else ROOT / "fixtures" / "toolbar" / "native"
        shutil.copyfile(origin / file, host / file)
    with (host / "Cargo.toml").open("a") as manifest:
        manifest.write('\n[[bin]]\nname = "code-sheet"\npath = "src/main.rs"\n')

    component, copied, command = materialize(*(
        (FIXTURE / name).read_text().strip() for name in
        ("component.html", "copied-icon.svg", "sheet-wash.svg", "pearl-wash.svg")
    ))
    generated_actions = []
    icon_paths = []
    for state, html in (("ready", component), ("copied", copied)):
        source = host / f"{state}.html"
        source.write_text(html + "\n")
        rust = subprocess.check_output(
            [*CARGO, "run", "--locked", "--quiet", "--example", "generate_gpui",
             "--target-dir", shared / "compiler", "--", "--viewport", "400x552",
             source, FIXTURE / "source.css"],
            cwd=ROOT, text=True,
        )
        (sources / f"{state}.rs").write_text(rust)
        generated_actions.append(re.findall(r'on_action\("([^"]+)", window, cx\)', rust))
        icon = "copy" if state == "ready" else "check"
        icon_paths.append(re.findall(rf'"(css-gpui/[^"]+)" => Some\([^\n]*lucide-{icon}\b', rust))

    if len(generated_actions[0]) != 2 or generated_actions[0] != generated_actions[1]:
        raise ValueError("the exported sheet must have two stable actions, Copy then Done")
    if len(icon_paths[0]) != 1 or icon_paths[0] != icon_paths[1]:
        raise ValueError("the copy and check icons must share a generated asset path")
    copy_action, done_action = generated_actions[0]
    (sources / "actions.rs").write_text(
        f"pub const COPY: &str = {json.dumps(copy_action)};\n"
        f"pub const DONE: &str = {json.dumps(done_action)};\n"
        f"pub const COMMAND: &str = {json.dumps(command)};\n"
        f"pub const COPY_ICON: &str = {json.dumps(icon_paths[0][0])};\n"
    )
    decoder = tools / "node_modules/wawoff2/bin/woff2_decompress.js"
    for font in ("geist-400", "geist-500", "geist-600", "geist-mono-400", "geist-mono-500"):
        ttf = sources / f"{font}.ttf"
        subprocess.run(["node", decoder, FIXTURE / "fonts" / f"{font}.woff2", ttf], check=True)
        if ttf.read_bytes()[:4] != b"\x00\x01\x00\x00":
            raise ValueError(f"{font} did not decode to a TrueType font")

    subprocess.run(
        [*CARGO, "build", "--locked", "--manifest-path", host / "Cargo.toml",
         "--target-dir", shared, "--bin", "code-sheet"], cwd=ROOT, check=True,
    )
    binary = host / "code-sheet"
    shutil.copy2(shared / "debug" / "code-sheet", binary)
    binary.replace(output / "code-sheet")
    generated_dir = output / "generated"
    generated_dir.mkdir(exist_ok=True)
    for file in ("ready.rs", "copied.rs", "actions.rs"):
        (sources / file).replace(generated_dir / file)
    for state in ("ready", "copied"):
        (host / f"{state}.html").replace(generated_dir / f"{state}.html")
    print(f"Generated Rust and compiler inputs: {generated_dir}")
    print(f"Native executable: {output / 'code-sheet'}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tools", type=Path)
    build(parser.parse_args().tools.resolve())
