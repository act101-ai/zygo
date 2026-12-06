;; A plugin that exports each extension point of PH§6.3. Each function gives a fixed reply from static data, except
;; `on-hook`, which gives back its payload. Memory: return areas at 1024, lists at 1600, text at 2048, the heap of
;; `cabi_realloc` from 16384.
(module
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

  ;; Text.
  (data (i32.const 2048) "req!")
  (data (i32.const 2056) "deny: rm")
  (data (i32.const 2072) "seg")
  (data (i32.const 2080) "short")
  (data (i32.const 2088) "echo")
  (data (i32.const 2096) "Echo.")
  (data (i32.const 2104) "{}")
  (data (i32.const 2112) "done")
  (data (i32.const 2120) "out\n")
  (data (i32.const 2128) "Facts.")
  (data (i32.const 2136) "slow")
  (data (i32.const 2144) "bad key")
  (data (i32.const 2152) "calls")

  ;; Return areas.
  ;; stage-result changed("req!")
  (data (i32.const 1024) "\01\00\00\00\00\08\00\00\04\00\00\00")
  ;; stage-result pass
  (data (i32.const 1056) "\00\00\00\00\00\00\00\00\00\00\00\00")
  ;; verdict deny("deny: rm")
  (data (i32.const 1120) "\02\00\00\00\08\08\00\00\08\00\00\00")
  ;; some(segment-text { text: "seg", drop: 7 })
  (data (i32.const 1152) "\01\00\00\00\18\08\00\00\03\00\00\00\07\00\00\00")
  ;; some("short")
  (data (i32.const 1184) "\01\00\00\00\20\08\00\00\05\00\00\00")
  ;; list<tool-def> of one at 1600
  (data (i32.const 1216) "\40\06\00\00\01\00\00\00")
  (data (i32.const 1600) "\28\08\00\00\04\00\00\00\30\08\00\00\05\00\00\00\38\08\00\00\02\00\00\00")
  ;; tool-result { text: "done", is-error: false }
  (data (i32.const 1248) "\40\08\00\00\04\00\00\00\00\00\00\00")
  ;; verb-output { stdout: "out\n", stderr: "", code: 3 }
  (data (i32.const 1280) "\48\08\00\00\04\00\00\00\00\00\00\00\00\00\00\00\03\00\00\00")
  ;; some("Facts.")
  (data (i32.const 1312) "\01\00\00\00\50\08\00\00\06\00\00\00")
  ;; check-result warn("slow")
  (data (i32.const 1344) "\01\00\00\00\58\08\00\00\04\00\00\00")
  ;; list<string> of one at 1632: "bad key"
  (data (i32.const 1376) "\60\06\00\00\01\00\00\00")
  (data (i32.const 1632) "\60\08\00\00\07\00\00\00")
  ;; list<count> of one at 1664: { name: "calls", value: 42 }
  (data (i32.const 1408) "\80\06\00\00\01\00\00\00")
  (data (i32.const 1664) "\68\08\00\00\05\00\00\00\2a\00\00\00\00\00\00\00")

  (func (export "zygo:host/proxy-stage@1.0.0#on-request")
    (param i32 i32 i32 i32 i32 i32 i32 i32 i32 i32) (result i32)
    i32.const 1024)
  (func (export "zygo:host/proxy-stage@1.0.0#on-response")
    (param i32 i32 i32 i32 i32 i32 i32) (result i32)
    i32.const 1056)
  (func (export "zygo:host/hook@1.0.0#on-hook")
    (param i32 i32 i32 i32 i32 i32) (result i32)
    i32.const 1088
    i32.const 1
    i32.store8
    i32.const 1092
    local.get 4
    i32.store
    i32.const 1096
    local.get 5
    i32.store
    i32.const 1088)
  (func (export "zygo:host/guard@1.0.0#check")
    (param i32 i32 i32 i32 i32 i32 i32) (result i32)
    i32.const 1120)
  (func (export "zygo:host/segment@1.0.0#render")
    (param i32 i32 i32 i32 i32) (result i32)
    i32.const 1152)
  (func (export "zygo:host/filter@1.0.0#matches")
    (param i32 i32 i32 i32) (result i32)
    i32.const 1)
  (func (export "zygo:host/filter@1.0.0#shape")
    (param i32 i32 i32 i32 i32 i32) (result i32)
    i32.const 1184)
  (func (export "zygo:host/tool@1.0.0#list")
    (result i32)
    i32.const 1216)
  (func (export "zygo:host/tool@1.0.0#call")
    (param i32 i32 i32 i32) (result i32)
    i32.const 1248)
  (func (export "zygo:host/verb@1.0.0#run")
    (param i32 i32 i32 i32 i32) (result i32)
    i32.const 1280)
  (func (export "zygo:host/sentence@1.0.0#sentence")
    (param i32 i32 i32 i32) (result i32)
    i32.const 1312)
  (func (export "zygo:host/doctor@1.0.0#check")
    (param i32 i32) (result i32)
    i32.const 1344)
  (func (export "zygo:host/config-check@1.0.0#check")
    (param i32 i32 i32 i32) (result i32)
    i32.const 1376)
  (func (export "zygo:host/metric@1.0.0#metric")
    (param i32 i32 i32 i32) (result i32)
    i32.const 1408)
)
