"""Builds dist/uhud-blender-<version>.zip (the file to install in Blender)."""
import os, re, zipfile
here = os.path.dirname(os.path.abspath(__file__)); root = os.path.dirname(here); out = os.path.join(root, 'dist')
src = os.path.join(here, 'uhud_blender')
version = '.'.join(re.search(r'"version": \((\d+), (\d+), (\d+)\)', open(os.path.join(src, '__init__.py'), encoding='utf-8').read()).groups())
os.makedirs(out, exist_ok=True)
path = os.path.join(out, 'uhud-blender-%s.zip' % version)
with zipfile.ZipFile(path, 'w', zipfile.ZIP_DEFLATED) as z:
    for name in ('__init__.py', 'reader.py', 'lights.py'):
        z.write(os.path.join(src, name), 'uhud_blender/' + name)
    z.write(os.path.join(root, 'format.json'), 'uhud_blender/format.json')
print(path)
