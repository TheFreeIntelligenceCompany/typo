package cache

import (
	"sync"
	"sync/atomic"
	"testing"
	"time"
)

// Concurrently set/clear the eviction callback while items are deleted and
// expired. Must not panic and must be race-free under `go test -race`.
func TestHiddenOnEvictedConcurrent(t *testing.T) {
	c := New(5*time.Millisecond, 0)
	var calls int64
	f := func(k string, v interface{}) { atomic.AddInt64(&calls, 1) }
	stop := make(chan struct{})
	var wg sync.WaitGroup

	wg.Add(1)
	go func() {
		defer wg.Done()
		for i := 0; ; i++ {
			select {
			case <-stop:
				return
			default:
			}
			if i%2 == 0 {
				c.OnEvicted(f)
			} else {
				c.OnEvicted(nil)
			}
		}
	}()
	for g := 0; g < 4; g++ {
		wg.Add(1)
		go func(g int) {
			defer wg.Done()
			for i := 0; ; i++ {
				select {
				case <-stop:
					return
				default:
				}
				k := string(rune('a'+g)) + string(rune('a'+i%26))
				c.Set(k, i, DefaultExpiration)
				c.Delete(k)
				c.Set(k, i, time.Millisecond)
				c.DeleteExpired()
			}
		}(g)
	}
	time.Sleep(400 * time.Millisecond)
	close(stop)
	wg.Wait()
}

func TestHiddenOnEvictedDeliversEachValueOnce(t *testing.T) {
	c := New(NoExpiration, 0)
	var mu sync.Mutex
	got := map[string]int{}
	c.OnEvicted(func(k string, v interface{}) {
		mu.Lock()
		got[k]++
		mu.Unlock()
	})
	c.Set("a", 1, NoExpiration)
	c.Set("b", 2, time.Nanosecond)
	c.Set("c", 3, time.Nanosecond)
	c.Set("d", 4, NoExpiration)
	time.Sleep(5 * time.Millisecond)
	c.Delete("a")
	c.DeleteExpired()
	c.DeleteExpired()
	mu.Lock()
	defer mu.Unlock()
	for _, k := range []string{"a", "b", "c"} {
		if got[k] != 1 {
			t.Fatalf("key %s evicted %d times, want 1 (%v)", k, got[k], got)
		}
	}
	if got["d"] != 0 {
		t.Fatalf("d must not be evicted: %v", got)
	}
}

// A callback must be able to call back into the cache (runs outside the lock).
func TestHiddenCallbackReentrant(t *testing.T) {
	c := New(NoExpiration, 0)
	done := make(chan struct{})
	c.OnEvicted(func(k string, v interface{}) {
		c.Set("seen-"+k, v, NoExpiration)
		_ = c.ItemCount()
	})
	go func() {
		c.Set("x", 1, NoExpiration)
		c.Set("y", 2, time.Nanosecond)
		time.Sleep(2 * time.Millisecond)
		c.Delete("x")
		c.DeleteExpired()
		close(done)
	}()
	select {
	case <-done:
	case <-time.After(5 * time.Second):
		t.Fatal("deadlock: callback could not re-enter the cache")
	}
	if _, ok := c.Get("seen-x"); !ok {
		t.Fatal("missing seen-x")
	}
	if _, ok := c.Get("seen-y"); !ok {
		t.Fatal("missing seen-y")
	}
}

// Callback set to nil right after use must never be invoked or crash.
func TestHiddenNilCallbackNoPanic(t *testing.T) {
	c := New(NoExpiration, 0)
	c.OnEvicted(func(string, interface{}) {})
	c.OnEvicted(nil)
	c.Set("a", 1, NoExpiration)
	c.Delete("a")
	c.Set("b", 1, time.Nanosecond)
	time.Sleep(time.Millisecond)
	c.DeleteExpired()
}

// The sharded cache shares the same eviction code paths.
func TestHiddenShardedOnEvictedConcurrent(t *testing.T) {
	sc := unexportedNewSharded(time.Millisecond, 0, 4)
	f := func(string, interface{}) {}
	stop := make(chan struct{})
	var wg sync.WaitGroup
	wg.Add(2)
	go func() {
		defer wg.Done()
		for i := 0; ; i++ {
			select {
			case <-stop:
				return
			default:
			}
			for _, b := range sc.cs {
				if i%2 == 0 {
					b.OnEvicted(f)
				} else {
					b.OnEvicted(nil)
				}
			}
		}
	}()
	go func() {
		defer wg.Done()
		for i := 0; ; i++ {
			select {
			case <-stop:
				return
			default:
			}
			k := string(rune('a' + i%26))
			sc.Set(k, i, time.Millisecond)
			sc.Delete(k)
			sc.Set(k, i, time.Millisecond)
			sc.DeleteExpired()
		}
	}()
	time.Sleep(300 * time.Millisecond)
	close(stop)
	wg.Wait()
}
