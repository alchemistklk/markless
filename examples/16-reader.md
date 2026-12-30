# Cache routing · 缓存路由

A request arrives with a long prefix. Replica A has a cache hit and a
longer queue. Replica B has a cache miss and a shorter queue.

```mermaid
flowchart TD
    R[新请求] --> A[副本 A · 命中]
    R --> B[副本 B · 未命中]
    A --> X[排队 56 ms]
    B --> Y[排队 9 ms]
    X --> P[剩余计算 8 ms]
    Y --> Q[完整计算 39 ms]
```

## Which replica responds first?

Assume queueing and computation happen in sequence and all other costs
are equal. These are illustrative values.

| Replica | Queue (ms) | Compute (ms) | Total (ms) |
|:--------|-----------:|-------------:|-----------:|
| A       |         56 |            8 |         64 |
| B       |          9 |           39 |         48 |

**B responds 16 ms sooner.** The hit saves 31 ms of computation, but A
spends an extra 47 ms in the queue.

## When does A win?

Hold B's total at 48 ms and A's computation at 8 ms. Let $q_A$ be A's
queueing time in milliseconds.

$$\underbrace{q_A}_{排队}+\underbrace{8}_{计算}<48\quad\Rightarrow\quad q_A<40\,\mathrm{ms}$$

At 40 ms the replicas tie. Below that threshold the cache hit pays off.

[More equations](15-math.md) · [More diagrams](14-mermaid-diagrams.md)
