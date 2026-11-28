"""Build the strict HTML/CSS samples with the shared GPUI host."""

import argparse
import fcntl
import os
from pathlib import Path
import shutil
import subprocess
import tempfile


TOOLBAR = Path(__file__).resolve().parent
ROOT = TOOLBAR.parents[1]
CARGO = ("cargo", "+1.95.0")
SAMPLES = {
    "toolbar": (None, "css-gpui-toolbar-host", None),
    "chroma-field": ((1040, 688), "chroma-field", "Chroma Field"),
}


def build(samples):
    target = ROOT / "target" / "toolbar"
    target.mkdir(parents=True, exist_ok=True)
    with (target / ".build.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        for sample in samples:
            build_locked(sample, target)


def build_locked(sample, target):
    viewport, binary, title = SAMPLES[sample]
    fixture = ROOT / "fixtures" / sample
    output = ROOT / "target" / sample
    output.mkdir(parents=True, exist_ok=True)
    viewport_args = []
    host_env = os.environ.copy()
    if viewport:
        width, height = viewport
        viewport_args = ["--viewport", f"{width}x{height}"]
        host_env.update(
            CSS_GPUI_DEFAULT_WIDTH=str(width),
            CSS_GPUI_DEFAULT_HEIGHT=str(height),
            CSS_GPUI_WINDOW_TITLE=title,
        )
    generated = subprocess.check_output(
        [*CARGO, "run", "--locked", "--quiet", "--example", "generate_gpui",
         "--target-dir", target / "compiler", "--", *viewport_args,
         fixture / "source.html", fixture / "source.css"],
        cwd=ROOT,
    )

    # Give each scene its own binary while sharing Cargo's GPUI dependencies.
    # Staging keeps generated code out of the checked-in host.
    executable = target / "debug" / binary
    with tempfile.TemporaryDirectory(prefix="host-", dir=output) as directory:
        host = Path(directory)
        (host / "src").mkdir()
        for file in ("Cargo.toml", "Cargo.lock", "src/main.rs"):
            shutil.copyfile(TOOLBAR / "native" / file, host / file)
        if output != target:
            with (host / "Cargo.toml").open("a") as manifest:
                manifest.write(f'\n[[bin]]\nname = "{binary}"\npath = "src/main.rs"\n')
        source = host / "src" / "generated.rs"
        source.write_bytes(generated)
        subprocess.run(
            [*CARGO, "build", "--locked", "--manifest-path", host / "Cargo.toml",
             "--target-dir", target, "--bin", binary],
            cwd=ROOT,
            env=host_env,
            check=True,
        )
        if output != target:
            published = host / binary
            shutil.copy2(executable, published)
            executable = published.replace(output / binary)
        source.replace(output / "generated.rs")

    print(f"Generated Rust: {output / 'generated.rs'}")
    print(f"Native executable: {executable}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("samples", nargs="*", default=["toolbar"])
    args = parser.parse_args()
    for sample in args.samples:
        if sample not in SAMPLES:
            parser.error(f"unknown sample {sample!r}, choose from {', '.join(SAMPLES)}")
    try:
        build(args.samples)
    except subprocess.CalledProcessError as error:
        raise SystemExit(error.returncode)
