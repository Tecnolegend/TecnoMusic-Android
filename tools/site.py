#!/usr/bin/env python3
"""Builds the website's text pages (docs/*.html) from the repository's Markdown.

    pip install markdown && python3 tools/site.py

docs/index.html is written by hand. Run this after editing PRIVACY.md,
SECURITY.md or docs/HOW-IT-WORKS.md.
"""
import pathlib
import re

import markdown

ROOT = pathlib.Path(__file__).resolve().parent.parent
SITE = "https://tecnolegend.github.io/TecnoMusic-Android/"
REPO = "https://github.com/Tecnolegend/TecnoMusic-Android"
PAGES = [
    ("docs/HOW-IT-WORKS.md", "how-it-works", "How it works",
     "How TecnoMusic plays, measures and recommends music on your phone: the audio engine, Flow, Sound map and its online sources."),
    ("PRIVACY.md", "privacy", "Privacy",
     "What TecnoMusic stores on your phone and every service it connects to. No account, ads, analytics or tracking."),
    ("SECURITY.md", "security", "Security",
     "How to check that a TecnoMusic download is genuine, how the app is protected, and how to report a security problem."),
]
# Links between the Markdown files become links between the pages.
LINKS = {"PRIVACY.md": "privacy.html", "SECURITY.md": "security.html", "docs/HOW-IT-WORKS.md": "how-it-works.html"}


def link(m):
    url, _, anchor = m.group(1).partition("#")
    if not url or "://" in url:
        return m.group(0)
    url = url.removeprefix("../")
    url = LINKS.get(url, f"{REPO}/blob/main/{url}")
    return f'href="{url}{"#" + anchor if anchor else ""}"'


def main():
    index = (ROOT / "docs/index.html").read_text()
    footer = index[index.index("<footer>"):index.index("</footer>")] + "</footer>"
    for src, slug, title, about in PAGES:
        body = markdown.markdown((ROOT / src).read_text(), extensions=["tables", "fenced_code", "toc", "sane_lists"])
        body = re.sub(r'href="([^"]*)"', link, body)
        body = body.replace("<table>", '<div class="tbl"><table>').replace("</table>", "</table></div>")
        nav = "".join(
            f'<a href="{s}.html"{" aria-current=page" if s == slug else ""}>{t}</a>' for _, s, t, _ in PAGES
        )
        page = f"""<!doctype html>
<html lang="en">
<!-- Generated from {src} by tools/site.py -->
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title} | TecnoMusic for Android</title>
<meta name="description" content="{about}">
<meta name="author" content="Tecnolegend">
<meta name="theme-color" content="#000000">
<link rel="canonical" href="{SITE}{slug}.html">
<link rel="icon" href="favicon.svg" type="image/svg+xml">
<link rel="apple-touch-icon" href="apple-touch-icon.png">
<meta property="og:type" content="article">
<meta property="og:title" content="{title} | TecnoMusic">
<meta property="og:description" content="{about}">
<meta property="og:url" content="{SITE}{slug}.html">
<meta property="og:image" content="{SITE}assets/og.png">
<meta name="twitter:card" content="summary_large_image">
<link rel="stylesheet" href="assets/site.css">
</head>
<body>
<header class="top"><a href="./" aria-label="TecnoMusic home"><img src="assets/logo.svg" alt="TecnoMusic" width="157" height="30"></a><nav aria-label="Main">{nav}<a class="keep" href="{REPO}/releases/latest">Download</a></nav></header>
<main class="doc">
{body}
</main>
{footer}
</body>
</html>
"""
        (ROOT / f"docs/{slug}.html").write_text(page)
        print(f"docs/{slug}.html")


if __name__ == "__main__":
    main()
