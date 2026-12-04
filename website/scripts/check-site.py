"""Check the actual static output: routes, fragments, metadata and local assets."""
from html.parser import HTMLParser
from pathlib import Path
from urllib.parse import unquote, urljoin, urlsplit
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[1] / "dist"
BASE = "https://juanfontes.github.io/dutop/"


class Page(HTMLParser):
    def __init__(self, path):
        super().__init__(convert_charrefs=True)
        self.path = path
        self.ids = set()
        self.links = []
        self.h1 = 0
        self.title = 0
        self.descriptions = 0
        self.canonicals = []
        self.feed(path.read_text())

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        if "id" in attrs:
            assert attrs["id"] not in self.ids, f"Duplicate ID in {self.path}: {attrs['id']}"
            self.ids.add(attrs["id"])
        self.h1 += tag == "h1"
        self.title += tag == "title"
        self.descriptions += tag == "meta" and attrs.get("name") == "description" and bool(attrs.get("content"))
        if tag == "link" and attrs.get("rel") == "canonical":
            self.canonicals.append(attrs.get("href"))
        if tag == "img":
            assert attrs.get("alt"), f"Image without alt text in {self.path}"
        for key in ("href", "src"):
            if attrs.get(key):
                self.links.append(attrs[key])
        for key in ("aria-controls", "aria-labelledby"):
            self.links.extend("#" + value for value in attrs.get(key, "").split())


def local_path(url):
    parsed = urlsplit(url)
    assert parsed.path.startswith("/dutop/"), f"Missing project base: {url}"
    path = ROOT / unquote(parsed.path.removeprefix("/dutop/"))
    if path.is_dir():
        path /= "index.html"
    assert path.resolve().is_relative_to(ROOT.resolve()), f"Path escaped site: {url}"
    assert path.is_file(), f"Missing local target: {url}"
    return path


def main():
    files = list(ROOT.rglob("*.html"))
    assert len(files) >= 14, "Build the complete website before checking it"
    pages = {path: Page(path) for path in files}
    links = 0
    for path, page in pages.items():
        relative = path.relative_to(ROOT).as_posix()
        url = BASE + relative.removesuffix("index.html")
        assert page.h1 == 1, f"Expected one H1: {path}"
        assert page.title == 1 and page.descriptions == 1, f"Missing page metadata: {path}"
        assert page.canonicals == [url], f"Wrong canonical URL: {path}"
        assert "main-content" in page.ids, f"Skip link target missing: {path}"
        for link in page.links:
            resolved = urljoin(url, link)
            parsed = urlsplit(resolved)
            if parsed.netloc != "juanfontes.github.io" or parsed.scheme not in ("http", "https"):
                continue
            target = local_path(resolved)
            if parsed.fragment and target.suffix == ".html":
                assert unquote(parsed.fragment) in pages[target].ids, f"Missing fragment: {resolved} (from {path})"
            links += 1
    sitemap = ET.parse(ROOT / "sitemap.xml")
    sitemap_urls = {loc.text for loc in sitemap.findall(".//{*}loc")}
    expected = {BASE + path.relative_to(ROOT).as_posix().removesuffix("index.html") for path in files if path.name != "404.html"}
    assert sitemap_urls == expected, "Sitemap does not match published pages"
    for url in sitemap_urls:
        local_path(url)
    for forbidden in ("docs", ".git", ".env", "node_modules"):
        assert not (ROOT / forbidden).exists(), f"Unexpected deployed directory: {forbidden}"
    print(f"Checked {len(pages)} pages, {links} local links/assets and {len(sitemap_urls)} sitemap entries.")


if __name__ == "__main__":
    main()
