#!/usr/bin/env python3
"""Write the output of `examples/calibrate.rs` (stdin) into `src/tuning.rs`."""
import re, sys, textwrap
from pathlib import Path

lines = sys.stdin.read().splitlines()
rows = [re.sub(r"// rmse .*-> +([\d.]+).*", r"// rmse \1", l) for l in lines if l.startswith("    (")]
advances = next(l for l in lines if l.startswith("('"))
advances = re.sub(r"(-?\d+)\)", r"\1.0)", advances).replace("', ", "'~")
advances = "\n".join(textwrap.wrap(advances, 100)).replace("~", ", ")

path = Path(__file__).parent.parent / "src/tuning.rs"
source = path.read_text()


def replace_table(source, name, body):
    return re.sub(rf"(const {name}: .*? = &\[\n).*?(\n\];)", lambda m: m[1] + body + m[2], source, flags=re.S)


source = replace_table(source, "STYLES", "\n".join(rows))
source = replace_table(source, "ADVANCES", textwrap.indent(advances, "    ") + ",")
path.write_text(source)
