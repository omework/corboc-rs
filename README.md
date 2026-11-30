# Corboc

Corboc is the compiler for Corbo, a systems programming language designed for memory safety, predictable memory management and performance without a garbage collector or a general-purpose allocator.

The compiler is implemented in Rust and targets C++.

## Roadmap to C++ code generation

### 1. Grammar and lexical analysis

- [x] Define the language grammar in EBNF.
- [x] Implement the lexer.
- [x] Audit grammar and lexer consistency.
- [x] Pass the complete lexer test suite.
- [ ] Validate the consolidated grammar and lexer.

### 2. Syntax analysis

- [ ] Implement or complete the parser and AST.
- [ ] Audit every grammar production against the parser.
- [ ] Parse the entire standard library.
- [ ] Extend the independent grammar oracle to all syntax categories.
- [ ] Test valid and invalid syntax and error reporting.

### 3. Semantic analysis

- [ ] Resolve modules, imports, names and scopes.
- [ ] Resolve types, generics, functions and methods.
- [ ] Validate expressions, assignments and function calls.
- [ ] Evaluate compile-time constants and validate annotations.
- [ ] Validate control flow and return types.

### 4. Memory and concurrency safety

- [ ] Validate ownership, moves and initialization.
- [ ] Validate references, mutable access and lifetimes.
- [ ] Validate pool allocations and allocation lifetimes.
- [ ] Validate stack regions and object lifetime guarantees.
- [ ] Validate thread transfers and asynchronous safety.
- [ ] Determine destruction and cleanup order.

### 5. Code generation readiness

- [ ] Define the validated representation consumed by the C++ backend.
- [ ] Make ownership transfers and cleanup operations explicit.
- [ ] Resolve compile-time constructs required by the backend.
- [ ] Validate the complete frontend against the standard library.
- [ ] Pass all positive and negative frontend tests.

## Next milestone

Generate C++ from validated Corbo programs.
