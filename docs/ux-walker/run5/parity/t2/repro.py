"""Report: with cached(..., condition=...) several threads asking for the same key sometimes never return."""
import threading, time
from cachetools import TTLCache, cached

cache = TTLCache(maxsize=100, ttl=60)
cond = threading.Condition()
calls = []

@cached(cache, condition=cond)
def slow(x):
    calls.append(x)
    time.sleep(0.3)
    return x * 2

results = []
threads = [threading.Thread(target=lambda: results.append(slow(21)), daemon=True) for _ in range(6)]
for t in threads: t.start()
for t in threads: t.join(timeout=5)
alive = sum(t.is_alive() for t in threads)
print("results:", results, "underlying calls:", len(calls), "threads still stuck:", alive)
raise SystemExit(1 if alive else 0)
