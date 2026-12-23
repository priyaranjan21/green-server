"""Builds index.html from the .md files here. Run: python3 build.py <output folder>"""
import html, re, sys, pathlib
import markdown
from PIL import Image

here = pathlib.Path(__file__).parent
out = pathlib.Path(sys.argv[1])
STATE = {"ok": ("ok", "Tested"), "part": ("part", "Partly tested"), "no": ("no", "Not tested yet")}
RESERVED = {"settings", "sidebar", "customize", "upgrade", "downloads"}

source = "\n".join((here / f"{n}.md").read_text() for n in "abc")
pages = []
for chunk in re.split(r"^@@ ", source, flags=re.M)[1:]:
    head, text = chunk.split("\n", 1)
    pages.append([part.strip() for part in head.split("|")] + [text])
used = RESERVED | {page[0] for page in pages}

def az():
    rows, letters = {}, ""
    for line in (here / "az.txt").read_text().splitlines():
        name, where, what, target = map(str.strip, line.split("|"))
        rows.setdefault(name[0].upper(), []).append(f"| [{name}](#{target}) | {what} | {where} |")
    jump = " ".join(f'<a href="#letter-{l.lower()}">{l}</a>' for l in rows)
    return f'<nav class="letters" aria-label="Letters">{jump}</nav>\n\n' + "\n\n".join(
        f"## {l}\n\n| Feature | What it does | Where |\n|---|---|---|\n" + "\n".join(r) for l, r in rows.items())

def figure(match):
    name, caption = match[1], html.escape(match[2].strip(), quote=True)
    width, height = Image.open(out / "img" / f"{name}.webp").size
    return (f'\n<figure><button type="button" aria-label="Enlarge picture"><img src="img/{name}.webp" width="{width // 2}" '
            f'height="{height // 2}" loading="lazy" alt="{caption}"></button><figcaption>{caption}</figcaption></figure>\n')

def heading(match, page):
    level, name = match[1], match[2]
    plain = html.unescape(re.sub("<.*?>", "", name))
    slug = re.sub(r"[^a-z0-9]+", "-", plain.lower().replace("’", "")).strip("-")
    if page == "a-to-z":
        slug = "letter-" + slug
    if slug in used:
        slug = f"{page}-{slug}"
    assert slug not in used, slug
    used.add(slug)
    label = html.escape(plain, quote=True)
    return f'<h{level} id="{slug}" data-name="{label}">{name}<a class="link" href="#{slug}" aria-label="Link to {label}">#</a></h{level}>'

def table(match):
    body = match[0]
    heads = re.findall(r"<th>(.*?)</th>", body)
    if len(heads) < 3:
        return f'<div class="scroll">{body}</div>'
    def row(r):
        cells = iter(heads)
        return re.sub(r"<td>", lambda _: f'<td data-l="{html.escape(next(cells), quote=True)}">', r[0])
    return '<div class="scroll">' + re.sub(r"<tr>\n<td>.*?</tr>", row, body, flags=re.S).replace("<table>", '<table class="stack">') + "</div>"

articles = []
for index, (id, group, title, text) in enumerate(pages):
    text = text.replace("{{AZ}}", az())
    text = re.sub(r"^@fig (\S+) \| (.*)$", figure, text, flags=re.M)
    for key, (css, word) in STATE.items():
        text = text.replace("{%s}" % key, f'<span class="state {css}">{word}</span>')
    body = markdown.markdown(text, extensions=["tables", "admonition", "fenced_code", "sane_lists"])
    body = re.sub(r"<h([23])>(.*?)</h\1>", lambda m: heading(m, id), body)
    body = re.sub(r"<table>.*?</table>", table, body, flags=re.S)
    body = re.sub(r"<pre>.*?</pre>", lambda m: f'<div class="code">{m[0]}<button type="button">Copy</button></div>', body, flags=re.S)
    body = re.sub(r'<a href="https', '<a rel="noopener" href="https', body)
    top = f"<h1>{title}</h1>"
    if id == "home":
        lead, body = re.match(r"\s*<p>(.*?)</p>(.*)", body, re.S).groups()
        top = (here / "hero.html").read_text().replace("{{LEAD}}", lead)
    before = pages[index - 1] if index else None
    after = pages[index + 1] if index + 1 < len(pages) else None
    foot = "".join(f'<a href="#{p[0]}"><span>{word}</span>{p[2]}</a>' for p, word in ((before, "Previous"), (after, "Next")) if p)
    if not after:
        foot += "<i></i>"
    articles.append(f'<article id="{id}" data-name="{title}" data-group="{group}"{" data-toc=no" if id == "a-to-z" else ""}{"" if index == 0 else " hidden"}>\n'
                    f'{top}\n<div class="text">\n{body}\n</div>\n<nav class="next" aria-label="More pages">{foot}</nav>\n</article>')

side, last = "", None
for id, group, title, _ in pages:
    if group != last:
        side += f"<h2>{group}</h2>\n"
        last = group
    side += f'<a href="#{id}">{title}</a>\n'

page = (here / "page.html").read_text()
page = page.replace("{{LOGO}}", (here / "logo.svg").read_text().strip()).replace("{{SIDE}}", side).replace("{{PAGES}}", "\n".join(articles))
ids = set(re.findall(r'\sid="([^"]+)"', page))
broken = sorted(set(re.findall(r'href="#([^"]+)"', page)) - ids)
pictures = {p.stem for p in (out / "img").glob("*.webp")} - set(re.findall(r"img/([\w-]+)\.webp", page))
print(len(pages), "pages,", len(page) // 1024, "KB, broken links:", broken, "unused pictures:", pictures)
(out / "index.html").write_text(page)
