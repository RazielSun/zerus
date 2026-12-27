;; One phase, excluding cancellations. Round to the nearest basis point.
(module
  (func (export "summarize_v1") (param $accepted i32) (param $remaining i32)
    (result i32) (local $total i32)
    (local.set $total (i32.add (local.get $accepted) (local.get $remaining)))
    (if (result i32) (i32.eqz (local.get $total))
      (then (i32.const -1))
      (else
        (i32.div_u
          (i32.add
            (i32.mul (local.get $accepted) (i32.const 10000))
            (i32.shr_u (local.get $total) (i32.const 1)))
          (local.get $total))))))
