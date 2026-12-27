"""usage: compare.py picture.ppm  -- mean difference from the reference picture of samples/room.uhud"""
import gzip, os, sys
a = open(sys.argv[1], 'rb').read()
b = gzip.decompress(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'reference.ppm.gz'), 'rb').read())
assert len(a) == len(b), "size differs"
mean = sum(abs(x - y) for x, y in zip(a, b)) / len(a)
print("mean difference %.3f of 255" % mean)
sys.exit(mean > 3)
