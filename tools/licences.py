"""Writes THIRD-PARTY-LICENSES.html. Run it after Cargo.lock changes: python tools/licences.py"""
import html, json, pathlib, subprocess

root = pathlib.Path(__file__).resolve().parent.parent
meta = json.loads(subprocess.run(
    ["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", "x86_64-pc-windows-msvc"],
    cwd=root, check=True, capture_output=True, encoding="utf-8").stdout)
packages = {package["id"]: package for package in meta["packages"]}
nodes = {node["id"]: node for node in meta["resolve"]["nodes"]}

# Only what ends up in the app: no build tools and no test tools.
wanted, todo = set(), list(meta["workspace_members"])
while todo:
    one = todo.pop()
    if one not in wanted:
        wanted.add(one)
        todo += [dep["pkg"] for dep in nodes[one]["deps"] if any(kind["kind"] is None for kind in dep["dep_kinds"])]

parts, texts, missing = [], {}, []
def add(name, licence, link, files):
    used = []
    for file in files:
        text = file.read_text(encoding="utf-8", errors="replace").strip()
        used.append(texts.setdefault(text, len(texts) + 1))
    parts.append((name, licence, link, used))

ui = root / "crates/desktop/ui"
add("Geist font", "OFL-1.1", "https://github.com/vercel/geist-font", [ui / "fonts/geist-LICENSE.txt"])
add("Geist Mono font", "OFL-1.1", "https://github.com/vercel/geist-font", [ui / "fonts/geist-mono-LICENSE.txt"])
add("Lucide icons", "ISC", "https://lucide.dev", [ui / "vendor/lucide-LICENSE.txt"])
add("xterm.js and its fit addon", "MIT", "https://xtermjs.org", [ui / "vendor/xterm-LICENSE.txt"])
for one in sorted((packages[id] for id in wanted), key=lambda p: (p["name"], p["version"])):
    if one["source"] is None:
        continue
    folder = pathlib.Path(one["manifest_path"]).parent
    files = sorted(f for f in folder.iterdir() if f.is_file()
                   and f.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "COPYRIGHT")))
    if not files:
        missing.append(one["name"])
    link = f"https://crates.io/crates/{one['name']}/{one['version']}"
    add(f"{one['name']} {one['version']}", one["license"] or "see text", link, files)

rows = "\n".join(
    f'<tr><td><a href="{html.escape(link)}">{html.escape(name)}</a></td><td>{html.escape(licence)}</td>'
    f'<td>{" ".join(f"""<a href="#t{n}">{n}</a>""" for n in used) or "in its source code"}</td></tr>'
    for name, licence, link, used in parts)
body = "\n".join(f'<h2 id="t{n}">Text {n}</h2>\n<pre>{html.escape(text)}</pre>' for text, n in texts.items())
(root / "THIRD-PARTY-LICENSES.html").write_text(f"""<!DOCTYPE html>
<html lang="en"><meta charset="utf-8"><title>Third-party licences in Green Server</title>
<style>body{{font:16px/1.5 system-ui,sans-serif;max-width:60rem;margin:2rem auto;padding:0 1rem}}td{{padding:.2rem 1rem .2rem 0}}pre{{white-space:pre-wrap;font-size:13px}}</style>
<h1>Third-party licences in Green Server</h1>
<p>Green Server contains these parts made by others. The source code of each one is behind its link.
QEMU, Ubuntu, cloudflared and Tailscale are not included. The app downloads them from their makers or MSYS2, under their own licences.</p>
<table>
{rows}
</table>
{body}
</html>
""", encoding="utf-8", newline="\n")
print(len(parts), "parts,", len(texts), "texts. No licence file in:", ", ".join(missing) or "none")
