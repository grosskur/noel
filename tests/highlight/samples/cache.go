// Package cache implements a small LRU cache with expiring entries and
// a background janitor that evicts stale items.
package cache

import (
	"context"
	"errors"
	"fmt"
	"sync"
	"time"
)

// ErrNotFound is returned when a key is missing or expired.
var ErrNotFound = errors.New("cache: key not found")

const (
	defaultTTL      = 5 * time.Minute
	maxEntries      = 1 << 16
	janitorInterval = 30 * time.Second
)

// State describes the lifecycle of an entry.
type State int

const (
	Fresh State = iota
	Stale
	Evicted
)

func (s State) String() string {
	switch s {
	case Fresh:
		return "fresh"
	case Stale:
		return "stale"
	default:
		return fmt.Sprintf("state(%d)", int(s))
	}
}

type entry[V any] struct {
	key     string
	value   V
	expires time.Time
	prev    *entry[V]
	next    *entry[V]
}

// Cache is safe for concurrent use.
type Cache[V any] struct {
	mu      sync.Mutex
	items   map[string]*entry[V]
	head    *entry[V]
	tail    *entry[V]
	ttl     time.Duration
	onEvict func(key string, value V)
}

// Option configures a Cache.
type Option[V any] func(*Cache[V])

// WithTTL sets how long entries live.
func WithTTL[V any](ttl time.Duration) Option[V] {
	return func(c *Cache[V]) { c.ttl = ttl }
}

// New returns an empty cache.
func New[V any](opts ...Option[V]) *Cache[V] {
	c := &Cache[V]{
		items: make(map[string]*entry[V], 64),
		ttl:   defaultTTL,
	}
	for _, opt := range opts {
		opt(c)
	}
	return c
}

// Get returns the value for key, moving it to the front.
func (c *Cache[V]) Get(key string) (V, error) {
	c.mu.Lock()
	defer c.mu.Unlock()
	var zero V
	e, ok := c.items[key]
	if !ok || time.Now().After(e.expires) {
		return zero, fmt.Errorf("get %q: %w", key, ErrNotFound)
	}
	c.moveToFront(e)
	return e.value, nil
}

// Put stores value under key, evicting the oldest entry when full.
func (c *Cache[V]) Put(key string, value V) {
	c.mu.Lock()
	defer c.mu.Unlock()
	if e, ok := c.items[key]; ok {
		e.value = value
		e.expires = time.Now().Add(c.ttl)
		c.moveToFront(e)
		return
	}
	e := &entry[V]{key: key, value: value, expires: time.Now().Add(c.ttl)}
	c.items[key] = e
	c.pushFront(e)
	if len(c.items) > maxEntries {
		c.removeLocked(c.tail)
	}
}

func (c *Cache[V]) pushFront(e *entry[V]) {
	e.next = c.head
	if c.head != nil {
		c.head.prev = e
	}
	c.head = e
	if c.tail == nil {
		c.tail = e
	}
}

func (c *Cache[V]) moveToFront(e *entry[V]) {
	if c.head == e {
		return
	}
	c.unlink(e)
	c.pushFront(e)
}

func (c *Cache[V]) unlink(e *entry[V]) {
	if e.prev != nil {
		e.prev.next = e.next
	} else {
		c.head = e.next
	}
	if e.next != nil {
		e.next.prev = e.prev
	} else {
		c.tail = e.prev
	}
	e.prev, e.next = nil, nil
}

func (c *Cache[V]) removeLocked(e *entry[V]) {
	c.unlink(e)
	delete(c.items, e.key)
	if c.onEvict != nil {
		c.onEvict(e.key, e.value)
	}
}

// Janitor evicts expired entries until ctx is done.
func (c *Cache[V]) Janitor(ctx context.Context) <-chan int {
	evicted := make(chan int, 1)
	go func() {
		defer close(evicted)
		ticker := time.NewTicker(janitorInterval)
		defer ticker.Stop()
		for {
			select {
			case <-ctx.Done():
				return
			case now := <-ticker.C:
				n := 0
				c.mu.Lock()
				for e := c.tail; e != nil && now.After(e.expires); e = c.tail {
					c.removeLocked(e)
					n++
				}
				c.mu.Unlock()
				evicted <- n
			}
		}
	}()
	return evicted
}

/* Describe formats a value for debugging, with a tab-separated
   header line. */
func Describe(v interface{}) string {
	const header = `key	value`
	switch x := v.(type) {
	case nil:
		return header + "\n<nil>"
	case string:
		return header + "\n" + x + "\t'" + string('x') + "'"
	case []byte:
		return fmt.Sprintf("%s\n%x", header, x)
	}
	return fmt.Sprint(v, true, 3.5e-2, 0x1F)
}
