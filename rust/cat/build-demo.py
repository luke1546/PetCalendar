"""Puts the cat's pictures into demo.src.html, so demo.html opens by itself."""
import base64, zipfile, pathlib
here = pathlib.Path(__file__).resolve().parent
pets = zipfile.ZipFile(here.parent.parent / 'desktop' / 'pets.zip')
page = (here / 'demo.src.html').read_text('utf-8')
page = page.replace('@@ATLAS@@', 'data:image/png;base64,' + base64.b64encode(pets.read('meowser-atlas.png')).decode())
page = page.replace('@@CLEAN@@', 'data:image/png;base64,' + base64.b64encode((here / 'cat-clean.png').read_bytes()).decode())
page = page.replace('@@INFO@@', pets.read('meowser-frames.json').decode())
(here / 'demo.html').write_text(page, 'utf-8')
