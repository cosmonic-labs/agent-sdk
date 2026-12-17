;; Requires a session function rather than an empty instance.
;; instantiate_pre typechecks clear even though the fixture never calls it.
;; Rebuild: wasm-tools parse component.wat -o component.wasm
(component
  (type $session (instance
    (type $scope (enum "entry" "session" "host"))
    (export "limit-scope" (type (eq $scope)))
    (type $index (option u32))
    (type $too-large (record
      (field "scope" 1) ;; exported limit-scope
      (field "limit" u64)
      (field "entry" $index)))
    (export "too-large" (type (eq $too-large)))
    (type $detail (option string))
    (type $error (variant
      (case "too-large" 4) ;; exported too-large
      (case "invalid-argument" string)
      (case "unavailable" string)
      (case "other" $detail)))
    (export "error" (type (eq $error)))
    (type $result (result (error 7))) ;; exported error
    (type $clear (func async (result $result)))
    (export "clear" (func (type $clear)))
  ))
  (import "cosmonic:agent/session@0.5.0" (instance $session-import (type $session)))
)
