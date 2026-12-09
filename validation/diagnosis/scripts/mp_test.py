from multiprocessing import Pool
import time
def f(x): return x * x
if __name__ == '__main__':
    t = time.time()
    with Pool(4) as p: print(p.map(f, range(8)), time.time() - t)
