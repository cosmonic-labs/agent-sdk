(component
  (core module $m (func (export "hello") (result i32) i32.const 42))
  (core instance $i (instantiate $m))
  (func $hello (result u32) (canon lift (core func $i "hello")))
  (instance $greet (export "hello" (func $hello)))
  (export "local:demo/greet@0.1.0" (instance $greet)))
