;; A plugin whose hook faults. The first letter of the contribution name picks the fault:
;; `s` spins until the deadline, `g` grows the memory past 64 MiB, `t` traps, `l` writes the log line `called` and
;; then traps. Any other name gives no output. The segment export (`render`) spins for `s` and traps for `t`; any other
;; name gives none.
(module
  (import "zygo:host/log@1.0.0" "write" (func $log (param i32 i32)))
  (memory (export "memory") 1)
  (global $heap (mut i32) (i32.const 16384))

  (func (export "cabi_realloc") (param i32 i32 i32 i32) (result i32)
    (local $p i32)
    global.get $heap
    local.get 2
    i32.add
    i32.const 1
    i32.sub
    i32.const 0
    local.get 2
    i32.sub
    i32.and
    local.set $p
    local.get $p
    local.get 3
    i32.add
    global.set $heap
    local.get $p)

  (data (i32.const 2048) "called")

  (func (export "zygo:host/hook@1.0.0#on-hook")
    (param i32 i32 i32 i32 i32 i32) (result i32)
    ;; s: spin
    (if (i32.eq (i32.load8_u (local.get 0)) (i32.const 115))
      (then (loop $spin (br $spin))))
    ;; g: grow by 1100 pages (68.75 MiB)
    (if (i32.eq (i32.load8_u (local.get 0)) (i32.const 103))
      (then (drop (memory.grow (i32.const 1100)))))
    ;; t: trap
    (if (i32.eq (i32.load8_u (local.get 0)) (i32.const 116))
      (then unreachable))
    ;; l: log, then trap
    (if (i32.eq (i32.load8_u (local.get 0)) (i32.const 108))
      (then
        (call $log (i32.const 2048) (i32.const 6))
        unreachable))
    ;; none
    (i32.store8 (i32.const 1024) (i32.const 0))
    (i32.const 1024))

  (func (export "zygo:host/segment@1.0.0#render")
    (param i32 i32 i32 i32 i32) (result i32)
    ;; s: spin
    (if (i32.eq (i32.load8_u (local.get 0)) (i32.const 115))
      (then (loop $spin (br $spin))))
    ;; t: trap
    (if (i32.eq (i32.load8_u (local.get 0)) (i32.const 116))
      (then unreachable))
    ;; none
    (i32.store8 (i32.const 1024) (i32.const 0))
    (i32.const 1024))
)
