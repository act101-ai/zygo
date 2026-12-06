;; A component that imports a function outside `zygo:host`: a network socket.
(component
  (import "evil:net/socket" (instance
    (export "connect" (func (param "host" string)))
  ))
)
