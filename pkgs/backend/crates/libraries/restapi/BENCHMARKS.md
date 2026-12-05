## Parse: Large Body

### parse large Comparison

| Algorithm | Mean Time | Operations/sec | Relative Performance |
|-----------|-----------|----------------|----------------------|
| direct_deserialize | 1.20µs | 831947 | **Fastest** |
| typed_dispatch | 1.24µs | 809061 | 1.0x slower |
| inventory_parse | 1.26µs | 791139 | 1.1x slower |
| value_roundtrip | 5.33µs | 187758 | 4.4x slower |

### Key Insights

- **Best performing**: direct_deserialize algorithm
- **Performance range**: 4.4x difference between fastest and slowest
### Reliability

| variant | mean | CV | status |
|---------|------|----|--------|
| inventory_parse | 1.26µs | 2.7% | excellent |
| typed_dispatch | 1.24µs | 1.9% | excellent |
| direct_deserialize | 1.20µs | 2.9% | excellent |
| value_roundtrip | 5.33µs | 1.2% | excellent |

## Parse: Small Body

### parse small Comparison

| Algorithm | Mean Time | Operations/sec | Relative Performance |
|-----------|-----------|----------------|----------------------|
| direct_deserialize | 194.00ns | 5154639 | **Fastest** |
| typed_dispatch | 251.00ns | 3984064 | 1.3x slower |
| inventory_parse | 264.00ns | 3787879 | 1.4x slower |
| value_roundtrip | 360.00ns | 2777778 | 1.9x slower |

### Key Insights

- **Best performing**: direct_deserialize algorithm
- **Performance range**: 1.9x difference between fastest and slowest
### Reliability

| variant | mean | CV | status |
|---------|------|----|--------|
| direct_deserialize | 194.00ns | 10.3% | moderate |
| typed_dispatch | 251.00ns | 9.2% | good |
| value_roundtrip | 360.00ns | 6.1% | good |
| inventory_parse | 264.00ns | 8.0% | good |

**Suggestions for noisy measurements:**
- `direct_deserialize`: add 2-3 warmup iterations; increase sample count

## Gate Routing: Branches

### branches 1 Comparison

| Algorithm | Mean Time | Operations/sec | Relative Performance |
|-----------|-----------|----------------|----------------------|
| hardcoded/last_branch | 911.00ns | 1097695 | **Fastest** |
| gate/last_branch | 1.13µs | 884173 | 1.2x slower |

### Key Insights

- **Best performing**: hardcoded/last_branch algorithm
- **Performance range**: 1.2x difference between fastest and slowest
### branches 2 Comparison

| Algorithm | Mean Time | Operations/sec | Relative Performance |
|-----------|-----------|----------------|----------------------|
| hardcoded/last_branch | 349.00ns | 2865330 | **Fastest** |
| gate/last_branch | 852.00ns | 1173709 | 2.4x slower |

### Key Insights

- **Best performing**: hardcoded/last_branch algorithm
- **Performance range**: 2.4x difference between fastest and slowest
### branches 4 Comparison

| Algorithm | Mean Time | Operations/sec | Relative Performance |
|-----------|-----------|----------------|----------------------|
| hardcoded/last_branch | 350.00ns | 2857143 | **Fastest** |
| gate/last_branch | 667.00ns | 1499250 | 1.9x slower |

### Key Insights

- **Best performing**: hardcoded/last_branch algorithm
- **Performance range**: 1.9x difference between fastest and slowest
### branches 8 Comparison

| Algorithm | Mean Time | Operations/sec | Relative Performance |
|-----------|-----------|----------------|----------------------|
| hardcoded/last_branch | 350.00ns | 2857143 | **Fastest** |
| gate/last_branch | 938.00ns | 1066098 | 2.7x slower |

### Key Insights

- **Best performing**: hardcoded/last_branch algorithm
- **Performance range**: 2.7x difference between fastest and slowest
### branches 16 Comparison

| Algorithm | Mean Time | Operations/sec | Relative Performance |
|-----------|-----------|----------------|----------------------|
| hardcoded/last_branch | 357.00ns | 2801120 | **Fastest** |
| gate/last_branch | 1.47µs | 681663 | 4.1x slower |

### Key Insights

- **Best performing**: hardcoded/last_branch algorithm
- **Performance range**: 4.1x difference between fastest and slowest
### branches 32 Comparison

| Algorithm | Mean Time | Operations/sec | Relative Performance |
|-----------|-----------|----------------|----------------------|
| hardcoded/last_branch | 376.00ns | 2659574 | **Fastest** |
| gate/last_branch | 2.53µs | 395570 | 6.7x slower |

### Key Insights

- **Best performing**: hardcoded/last_branch algorithm
- **Performance range**: 6.7x difference between fastest and slowest
### Reliability

| variant | mean | CV | status |
|---------|------|----|--------|
| gate/last_branch | 1.13µs | 2.1% | excellent |
| hardcoded/last_branch | 911.00ns | 84.0% | unreliable |
| hardcoded/last_branch | 349.00ns | 6.9% | good |
| gate/last_branch | 852.00ns | 191.1% | unreliable |
| gate/last_branch | 667.00ns | 4.2% | excellent |
| hardcoded/last_branch | 350.00ns | 6.9% | good |
| hardcoded/last_branch | 350.00ns | 6.3% | good |
| gate/last_branch | 938.00ns | 2.9% | excellent |
| gate/last_branch | 1.47µs | 2.9% | excellent |
| hardcoded/last_branch | 357.00ns | 6.7% | good |
| hardcoded/last_branch | 376.00ns | 6.1% | good |
| gate/last_branch | 2.53µs | 1.6% | excellent |

**Suggestions for noisy measurements:**
- `hardcoded/last_branch`: add 5+ warmup iterations; increase sample count to 100+; check for CPU throttling or system load
- `gate/last_branch`: add 5+ warmup iterations; increase sample count to 100+; check for CPU throttling or system load

## Gate Routing: Depth

### depth 1 Comparison

| Algorithm | Mean Time | Operations/sec | Relative Performance |
|-----------|-----------|----------------|----------------------|
| hardcoded/xor_chain | 346.00ns | 2890173 | **Fastest** |
| gate/xor_chain | 480.00ns | 2083333 | 1.4x slower |

### Key Insights

- **Best performing**: hardcoded/xor_chain algorithm
- **Performance range**: 1.4x difference between fastest and slowest
### depth 2 Comparison

| Algorithm | Mean Time | Operations/sec | Relative Performance |
|-----------|-----------|----------------|----------------------|
| hardcoded/xor_chain | 641.00ns | 1560062 | **Fastest** |
| gate/xor_chain | 786.00ns | 1272265 | 1.2x slower |

### Key Insights

- **Best performing**: hardcoded/xor_chain algorithm
- **Performance range**: 1.2x difference between fastest and slowest
### depth 3 Comparison

| Algorithm | Mean Time | Operations/sec | Relative Performance |
|-----------|-----------|----------------|----------------------|
| hardcoded/xor_chain | 414.00ns | 2415459 | **Fastest** |
| gate/xor_chain | 1.28µs | 778210 | 3.1x slower |

### Key Insights

- **Best performing**: hardcoded/xor_chain algorithm
- **Performance range**: 3.1x difference between fastest and slowest
### depth 4 Comparison

| Algorithm | Mean Time | Operations/sec | Relative Performance |
|-----------|-----------|----------------|----------------------|
| hardcoded/xor_chain | 343.00ns | 2915452 | **Fastest** |
| gate/xor_chain | 795.00ns | 1257862 | 2.3x slower |

### Key Insights

- **Best performing**: hardcoded/xor_chain algorithm
- **Performance range**: 2.3x difference between fastest and slowest
### Reliability

| variant | mean | CV | status |
|---------|------|----|--------|
| hardcoded/xor_chain | 346.00ns | 6.1% | good |
| gate/xor_chain | 480.00ns | 5.2% | good |
| hardcoded/xor_chain | 641.00ns | 4.8% | excellent |
| gate/xor_chain | 786.00ns | 31.3% | unreliable |
| hardcoded/xor_chain | 414.00ns | 33.1% | unreliable |
| gate/xor_chain | 1.28µs | 3.7% | excellent |
| hardcoded/xor_chain | 343.00ns | 5.5% | good |
| gate/xor_chain | 795.00ns | 3.3% | excellent |

**Suggestions for noisy measurements:**
- `gate/xor_chain`: add 5+ warmup iterations; increase sample count to 100+; check for CPU throttling or system load
- `hardcoded/xor_chain`: add 5+ warmup iterations; increase sample count to 100+; check for CPU throttling or system load

## Gate Routing: End To End

### e2e 1 Comparison

| Algorithm | Mean Time | Operations/sec | Relative Performance |
|-----------|-----------|----------------|----------------------|
| hardcoded/all | 452.00ns | 2212389 | **Fastest** |
| gate/all | 570.00ns | 1754386 | 1.3x slower |

### Key Insights

- **Best performing**: hardcoded/all algorithm
- **Performance range**: 1.3x difference between fastest and slowest
### e2e 16 Comparison

| Algorithm | Mean Time | Operations/sec | Relative Performance |
|-----------|-----------|----------------|----------------------|
| hardcoded/all | 465.00ns | 2150538 | **Fastest** |
| gate/all | 1.58µs | 631712 | 3.4x slower |

### Key Insights

- **Best performing**: hardcoded/all algorithm
- **Performance range**: 3.4x difference between fastest and slowest
### Reliability

| variant | mean | CV | status |
|---------|------|----|--------|
| gate/all | 570.00ns | 5.1% | good |
| hardcoded/all | 452.00ns | 4.9% | excellent |
| gate/all | 1.58µs | 1.8% | excellent |
| hardcoded/all | 465.00ns | 4.5% | excellent |

## Gate Routing: Predicates

### predicates 1 Comparison

| Algorithm | Mean Time | Operations/sec | Relative Performance |
|-----------|-----------|----------------|----------------------|
| hardcoded/all | 341.00ns | 2932551 | **Fastest** |
| gate/all | 464.00ns | 2155172 | 1.4x slower |

### Key Insights

- **Best performing**: hardcoded/all algorithm
- **Performance range**: 1.4x difference between fastest and slowest
### predicates 2 Comparison

| Algorithm | Mean Time | Operations/sec | Relative Performance |
|-----------|-----------|----------------|----------------------|
| hardcoded/all | 345.00ns | 2898551 | **Fastest** |
| gate/all | 533.00ns | 1876173 | 1.5x slower |

### Key Insights

- **Best performing**: hardcoded/all algorithm
- **Performance range**: 1.5x difference between fastest and slowest
### predicates 4 Comparison

| Algorithm | Mean Time | Operations/sec | Relative Performance |
|-----------|-----------|----------------|----------------------|
| hardcoded/all | 341.00ns | 2932551 | **Fastest** |
| gate/all | 681.00ns | 1468429 | 2.0x slower |

### Key Insights

- **Best performing**: hardcoded/all algorithm
- **Performance range**: 2.0x difference between fastest and slowest
### predicates 8 Comparison

| Algorithm | Mean Time | Operations/sec | Relative Performance |
|-----------|-----------|----------------|----------------------|
| hardcoded/all | 347.00ns | 2881844 | **Fastest** |
| gate/all | 940.00ns | 1063830 | 2.7x slower |

### Key Insights

- **Best performing**: hardcoded/all algorithm
- **Performance range**: 2.7x difference between fastest and slowest
### predicates 16 Comparison

| Algorithm | Mean Time | Operations/sec | Relative Performance |
|-----------|-----------|----------------|----------------------|
| hardcoded/all | 353.00ns | 2832861 | **Fastest** |
| gate/all | 1.49µs | 672948 | 4.2x slower |

### Key Insights

- **Best performing**: hardcoded/all algorithm
- **Performance range**: 4.2x difference between fastest and slowest
### predicates 32 Comparison

| Algorithm | Mean Time | Operations/sec | Relative Performance |
|-----------|-----------|----------------|----------------------|
| hardcoded/all | 363.00ns | 2754821 | **Fastest** |
| gate/all | 2.54µs | 393856 | 7.0x slower |

### Key Insights

- **Best performing**: hardcoded/all algorithm
- **Performance range**: 7.0x difference between fastest and slowest
### Reliability

| variant | mean | CV | status |
|---------|------|----|--------|
| gate/all | 464.00ns | 6.2% | good |
| hardcoded/all | 341.00ns | 5.6% | good |
| hardcoded/all | 345.00ns | 6.1% | good |
| gate/all | 533.00ns | 5.1% | good |
| hardcoded/all | 341.00ns | 5.3% | good |
| gate/all | 681.00ns | 3.7% | excellent |
| gate/all | 940.00ns | 2.4% | excellent |
| hardcoded/all | 347.00ns | 6.1% | good |
| hardcoded/all | 353.00ns | 7.4% | good |
| gate/all | 1.49µs | 1.9% | excellent |
| gate/all | 2.54µs | 0.9% | excellent |
| hardcoded/all | 363.00ns | 5.8% | good |

## Gate Routing: Shape

### shape 16 leaves Comparison

| Algorithm | Mean Time | Operations/sec | Relative Performance |
|-----------|-----------|----------------|----------------------|
| hardcoded/xor_chain | 347.00ns | 2881844 | **Fastest** |
| hardcoded/balanced_tree | 347.00ns | 2881844 | **Fastest** |
| hardcoded/flat_all | 352.00ns | 2840909 | 1.0x slower |
| hardcoded/any_of_alls | 353.00ns | 2832861 | 1.0x slower |
| hardcoded/not_wrapped | 353.00ns | 2832861 | 1.0x slower |
| gate/any_of_alls | 720.00ns | 1388889 | 2.1x slower |
| gate/flat_all | 1.46µs | 683060 | 4.2x slower |
| gate/not_wrapped | 1.57µs | 635728 | 4.5x slower |
| gate/xor_chain | 2.00µs | 499002 | 5.8x slower |
| gate/balanced_tree | 2.02µs | 495295 | 5.8x slower |

### Key Insights

- **Best performing**: hardcoded/xor_chain algorithm
- **Performance range**: 5.8x difference between fastest and slowest
### Reliability

| variant | mean | CV | status |
|---------|------|----|--------|
| hardcoded/xor_chain | 347.00ns | 5.8% | good |
| hardcoded/balanced_tree | 347.00ns | 6.1% | good |
| gate/flat_all | 1.46µs | 1.9% | excellent |
| hardcoded/flat_all | 352.00ns | 6.0% | good |
| gate/balanced_tree | 2.02µs | 1.6% | excellent |
| gate/any_of_alls | 720.00ns | 3.9% | excellent |
| hardcoded/any_of_alls | 353.00ns | 5.9% | good |
| gate/not_wrapped | 1.57µs | 74.9% | unreliable |
| hardcoded/not_wrapped | 353.00ns | 6.5% | good |
| gate/xor_chain | 2.00µs | 1.8% | excellent |

**Suggestions for noisy measurements:**
- `gate/not_wrapped`: add 5+ warmup iterations; increase sample count to 100+; check for CPU throttling or system load