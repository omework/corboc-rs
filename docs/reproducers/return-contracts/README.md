# Public contract masking boundary

`broad-caller.crb` is a valid choose definition with an overly broad caller
contract. The approved contract-only caller policy must reject `b.value` while
selected is alive: `a | b` still permits acquiring b, even though flag is true.
The definition itself is valid; unused declared alternatives are permitted.

The current interim producer instead expands choose's body and learns that a
was selected. It currently accepts this caller. This is an explicit integration
gap (OWN-061/063), not evidence of signature-only caller enforcement. No extra
ownership validator or source-specific rejection was added to hide the gap.

Conditional `when` clauses have been removed from return annotations. A known
true input alone therefore cannot refine the declared `a | b` source set. Keep
this reproducer visible until contract-only caller enforcement is integrated.
