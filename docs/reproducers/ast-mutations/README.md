# AST mutation source regressions

`empty-closure.crb` records PARSE-006, an existing parser ambiguity discovered
while testing the new producer interface. `closure_parameters` recognizes the
same empty header as DOUBLE_PIPE_OPERATOR and as PIPE/empty/PIPE. The ordinary
parser reports Ambiguous(source_file); no later stage is claimed successful.

The non-empty typed-closure fixture used by producer tests parses and types
normally. Neither a test skip nor a second parsing path was introduced. The empty
case remains here and has a source-driven rejection regression until its grammar
representation is addressed.
