"""usage: compare.py picture.ppm [NAME]  -- mean difference from tests/NAME.ppm.gz (default: reference, of samples/room.uhud)"""
import gzip, os, sys
a = open(sys.argv[1], 'rb').read()
b = gzip.decompress(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), (sys.argv[2] if len(sys.argv) > 2 else 'reference') + '.ppm.gz'), 'rb').read())
assert len(a) == len(b), "size differs"
mean = sum(abs(x - y) for x, y in zip(a, b)) / len(a)
print("mean difference %.3f of 255" % mean)
sys.exit(mean > 3)
