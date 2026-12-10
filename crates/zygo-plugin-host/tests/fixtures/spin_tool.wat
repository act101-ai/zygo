;; A plugin with a proxy stage and one tool. The stage passes. The tool `call` spins for a while, so that parallel
;; calls overlap, then gives `tool-result { text: "done", is-error: false }`. Memory: return areas at 1024, the tool
;; list at 1216 and 1600, text at 2048, the heap of `cabi_realloc` from 16384.
(module
  (memory (export "memory") 1)
  (global $heap (mut i32) (i32.const 16384))

  (func (export "cabi_realloc") (param i32 i32 i32 i32) (result i32)
    (local $p i32)
    (local.set $p
      (i32.and
        (i32.sub (i32.add (global.get $heap) (local.get 2)) (i32.const 1))
        (i32.sub (i32.const 0) (local.get 2))))
    (global.set $heap (i32.add (local.get $p) (local.get 3)))
    (local.get $p))

  (data (i32.const 2048) "done")
  (data (i32.const 2056) "t")
  (data (i32.const 2064) "spin")
  (data (i32.const 2072) "{}")

  ;; stage-result pass
  (data (i32.const 1056) "\00\00\00\00\00\00\00\00\00\00\00\00")
  ;; list<tool-def> of one at 1600: { name: "t", description: "spin", schema: "{}" }
  (data (i32.const 1216) "\40\06\00\00\01\00\00\00")
  (data (i32.const 1600) "\08\08\00\00\01\00\00\00\10\08\00\00\04\00\00\00\18\08\00\00\02\00\00\00")
  ;; tool-result { text: "done", is-error: false }
  (data (i32.const 1248) "\00\08\00\00\04\00\00\00\00\00\00\00")

  (func (export "zygo:host/proxy-stage@1.0.0#on-request")
    (param i32 i32 i32 i32 i32 i32 i32 i32 i32 i32) (result i32)
    i32.const 1056)
  (func (export "zygo:host/proxy-stage@1.0.0#on-response")
    (param i32 i32 i32 i32 i32 i32 i32) (result i32)
    i32.const 1056)
  (func (export "zygo:host/tool@1.0.0#list") (result i32)
    i32.const 1216)
  (func (export "zygo:host/tool@1.0.0#call") (param i32 i32 i32 i32) (result i32)
    (local $n i32)
    (local.set $n (i32.const 30000000))
    (loop $spin
      (local.set $n (i32.sub (local.get $n) (i32.const 1)))
      (br_if $spin (local.get $n)))
    i32.const 1248)
)
