(component
  (import "local:demo/clock@0.1.0" (instance $clock
    (export "now" (func (result u64)))))
  (import "local:demo/handle@0.1.0" (instance $handle
    (export "handle" (type (sub resource)))))
  (component $inner
    (import "clock" (instance $c (export "now" (func (result u64)))))
    (core module $m (func (export "hello") (result i32) i32.const 42))
    (core instance $i (instantiate $m))
    (func $hello (result u32) (canon lift (core func $i "hello")))
    (instance $greet (export "hello" (func $hello)))
    (export "greet" (instance $greet)))
  (instance $in (instantiate $inner (with "clock" (instance $clock))))
  (alias export $in "greet" (instance $g))
  (export "local:demo/greet@0.1.0" (instance $g)))
