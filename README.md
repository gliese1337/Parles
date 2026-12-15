Parles - A Paren-less Lisp (Sort Of)
=====

Parles is a concatenative programming language, like Factor, Joy, or FORTH. It is a common complaint among non-Lisp lovers that Lisps just have to darn many parentheses. It turns out, however, that if you're willing to introduce a minimal level of static typing into your Lisp (and disallow variadic functions), bracketing information can be fully recovered by the type system without needing to actually type any parentheses.

The current experimental implementation is done entirely in Python, running on a custom virtual machine, but the ultimate goal is to integrate with LLVM. The operational semantics were designed in Racket.

Parles still allows you to use parentheses if you want, for purposes of clarity. If parentheses are present, the type system will ensure that nothing _outside_ of the parentheses acts as an argument to anything _inside_ the parentheses. This means you can fully parenthesize your Parles code exactly like you would Scheme, and it will work just the same. If you want, however, you can leave any or all of them out, and just miss out on a little bit of extra type checking (you might run in to problems if you make a typo, but the type checker still manages to find a valid parenthesization that wasn't the one you had in mind!). Parles's parenthesization rules are much broader than Scheme's, though; if you like calling functions like `foo(a, b)` instead of `(foo a b)`, you go right ahead! The type system will just prevent you from doing something confusing like `(foo a) b`.

Because they ensure no outside data dependencies, parentheses in Parles can theoretically be used to indicate opportunities for automatic parallelism. This functionality is not currently implemented, and automatic bracket recovery through the type system could eventually allow for much more aggressive automatic parallelization, but interpreting programmer-written parens as parallelization annotations may be a useful step in improving Parles implementations.

Parentheses in Parles also delimit variable scopes. If you want to mark off scopes without opting-in to the type restrictions of parentheses, or if you just like the look of curly braces, you can use curly braces for that. Inspired by FORTH, square brackets (`[` and `]`) are used to delimit _quotes_- Parles's version of anonymous functions/closures.

Because of row type inference, there is never any need to declare the arguments to a function. Parles is very big on encouraging point-free style! Sometimes, though, you really need variable names for clarity, if nothing else; thus, all three block types (parens, curly braces, and square brackets) provide syntax for binding arguments to variables on entry to that scope. Observe the following two equivalent definitions of an anonymous function that adds together the quotient and modulus of two numbers:

    [x : num y : num -> + /% x y]
    [+ /%]

In the first case, the presence of the arrow keyword `->` indicates that everything before it should be interpreted as variable bindings ands type declarations. In the second case, the type system knows how many arguments the sum and divmod operators take, and will automatically construct the appropriate signature for the function. Declaring variables this way also allows you to break out of the absolutely-no-external-dependencies parenthesization rule. Because it requires arguments, `(+ /%)` will not typecheck. `(x : num y : num -> + /% x y)`, however, will. The reasoning here is that, while the language seems to be breaking its own rules by allowing you to make parens take arguments, it's not letting you take any _implicit_ arguments; any arguments to parens must be bound as variables, and we can actually desugar this to

    {x : num y : num -> (+ /% x y)}

These simple examples also demonstrate the ease with which Parles handles multivalue return. There is no need to use destructuring assignment to temporary variables, or `call-with-values`, or any other special construct; the multiple return values of `/%` automatically fill in both argument slots for `+`.

Sequencing Sugar
=====

These examples are also sufficient to demonstrate something interesting about Parles evaluation order, where the Lisp heritage really shines through even when you write in fully concatenative style. Most concatenative languages evaluate top-to-bottom and left-to-right; essentially, they end up with RPN arithmetic, familiar from HP calculators, but extending to all constructs, not just arithmetic operators.

Lisps, on the other hand (and just every other programming language), put the arguments to a function _after_ the name of the function. So, Parles does that same thing, to keep it looking familiar. This has the natural consequence, however, that Parles programs actually evaluate from _bottom to top_ and _right to left_. The right to left thing is no big deal within one line- it's exactly what we wanted- but bottom to top is a little weird. The simple fix would be to make line breaks significant, and re-order things base on line boundaries rather than treating Parles code as a single continous character stream that starts evaluation at the end. That, however, has ergonomic difficulties: you can no longer break up lines purely for formatting convenience. So, one way or another, we're going to need either an explicit "end-of-(logical, not necessarily formatted)-line" indicator or an explicit line continuation character (like Python's `\`) to control the order in which lines are executed and keep things sensible.

Parles handles this by means of the `;` sequencing operator. Within any given scope, a block of tokens occurring prior to a semicolon operator is moved to the end of the scope during parsing. When multiple semicolons are present in a single scope, this results in reversing the order of the semicolon-delimited blocks, while leaving token order unchanged within each block. By using curly braces and putting semicolons at the end of every line, you can make Parles look pretty much like a standard block-structured imperative Algol-family programming language.

The semicolon operator is purely syntactic sugar; reordering code by hand has exactly the same effect. Much like parens are a special kind of block with significance to the type system, Parles also has a type-sensitive sequencing construct: the pipe operator, `|`. Inspired by the Unix shell pipe, the pipe operator not only re-orders blocks of tokens, but ensures that the output type of the preceding block exactly matches the input type of the block following. While semicolons allow arbitrary unused arguments to "float" by on the concatenative stack, the pipe operator prevents this (at least as far as the effected blocks are concerned; the pipe operator does not enforce a completely empty data stack, and other code may have already placed things there that go ignored throughout the pipe).

The pipe operator can also be used to simulate infix operators. In situations where the pipe is not already delimited by semicolons (or other pipes) on both sides, it is necessary to use parens or curly braces to limit the scope of reordering. For example, the expression

    ((1 |+ 2) |* (3 |+ 4))

evaluates to `21`. What is actually going on is that the typechecker verifies that `1` produces a number while `+ 2` requires a number, similarly for `3` and `+ 4`, and for `(1 |+ 2)` and `* (3 |+ 4)`, and then performs re-ordering to produce

    (* (+ 4 3) (+ 2 1))

Uniform Call Syntax
=====

Parles has one more bit of more specialized sequencing sugar: the `.`, or method call, operator, which is used to simulate the dot-syntax method calls of OO languages like C++ or Java. Inspired by the D language's Uniform Function Call Syntax, it simply re-writes expressions of the form `bar.foo baz` to `foo bar baz`. Like the pipe, the `.` operator can also be used to simulate infix operations.

Also like the `|` operator, the `.` operator imposes some type restrictions: the receiver (whatever comes before the dot- the thing that you're calling a method on) must take no arguments and produce exactly one output, while the method call must take at last one argument (the receiver, self, or 'this' argument). Unlike the other sequencing operators, though, `.` comes with syntactic restrictions: it cannot occur at the beginning or end of a scope (i.e., there must be a receiver expression before it and a method to call after it, not a block or file boundary), and the method must be a single word, not a block, string, or any other expression. Violating those restrictions is a parse error.

The receiver, however, can be any arbitrary expression of the correct type, thus allowing for method chaining (i.e., `foo.bar(baz).qux(fred)`). The receiver is taken to be everything to the left of the `.` operator up to the last `;`, `|`, or opening block boundary. The re-writing action of the `.` operator can thus be simply described as moving a single word to its right leftwards to the last other sequencing operator or opening block boundary.

Non-Argument Variables
=====

In addition to binding arguments at the beginning of block scopes, Parles has special syntax for binding new variables at arbitrary positions. Binding expressions behave like functions which require one input and produce no outputs, and are written with a `\` followed immediately by a variable name (and type declaration). The scope of a variable binding extends over any code that executes after the binding in the same scope. If you only ever write variable bindings at the beginning of a line that ends with a semicolon, it's quite straightforward- the scope extends across all subsequent lines. In other cases, however, variable scope can become quite confusing given all of the re-ordering that may occur.

    {
        \greeting : str "hello";
        print greeting
    };
    print greeting _error -_ greeting _is out of scope here_

Variable bindings are desugared in the parser to curly-brace argument binding blocks. The above example is thus equivalent to

    {
        {   greeting : str ->
            print greeting
        } "hello";
        print greeting _error_
    }

In theory, Parles variables are immutable. However, they can be shadowed in lower scopes, which can look a lot like modification. For example,

    \word : str "Hello";
    print word;
    \word : str "Goodbye";
    print word;

is equivalent to

    {word : str ->
        print word;
        {word : str ->
            print word
        } "Goodbye";
    } "Hello";

Reassignments thus do not effect closure variables in higher scopes, and most likely will not occupy the same memory (though they may if the compiler can determine that usage of the two variables does not overlap).

Named Functions
=====

Parles has no special syntax for named functions; named functions are just quotes that have been bound to variables.

    \swap : (A any any -> A any any)
    [a : any b : any -> b a]

Function type signatures include an initial row type variable before the input and output types. These are necessary to include in order to indicate constraints on the types of related functions (like the arguments to `if`, described below). The rest of each stack is written top first, in the same order as the arguments of a call. The type declaration is optional; `\swap [a b -> b a]` is given the same type by inference.

A name bound directly to a quote like this is a _word_, and behaves exactly like a built-in function such as `print`, `+`, or `/%`: it executes whenever it is referenced, and it is polymorphic, so each reference may use it at different types and at a different stack depth. Thus, passing functions as arguments uniformly requires the use of quoting square brackets (or referencing a function which itself returns a function). We can thus write

    / swap 3 6

as an equivalent for

    / 6 3

In fact, as far as the type system is concerned, _all_ variables and constants are functions. Non-quote-valued variables are treated as constant functions which take no input, as are literal constant expressions.

Recursion
=====

A word is in scope inside the quote it is bound to, so a function can call itself:

    \fact [n -> if = n 0 [1] [* n fact - n 1]];
    \fib [n -> if < n 2 [n] [+ fib - n 1 fib - n 2]];
    fact 10;
    fib 20

No type declaration is needed; the type of a recursive word is inferred, and it is just as polymorphic inside its own body as outside. A function whose effect on the stack depends on its argument, such as one that pushes `n` items, has no type and is rejected.

Words that are defined one straight after another, with no other code between the definitions, are also in scope inside each other's quotes, so they can be mutually recursive, and a word may be used by a definition written before it:

    \even [n -> if = n 0 [print "even"] [odd - n 1]];
    \odd [n -> if = n 0 [print "odd"] [even - n 1]];
    even 10

Any other code between two definitions ends the group: in `\f [g]; f; \g [1]` the word `g` is not in scope inside `f`, because `f` could otherwise run before `g` exists.

All of this applies only to names bound directly to quotes. One consequence is that such a name cannot be redefined in terms of its previous definition: in `\inc [+ 1]; \inc [inc inc]`, the second `inc` calls itself, not the first. Another is that within a group a word takes precedence over an outer variable of the same name, even in a quote written before the word.

Type Variables and Signatures
=====

Inside a type declaration, a row variable is any ordinary name in the first position of a stack. A value type variable is written with a leading apostrophe, and `any` is an anonymous type variable, different at each occurrence, whose meaning is left to inference.

    \swap : (A 'x 'y -> A 'y 'x) [a b -> b a]

A declaration on a word is a signature. The quote must really be as general as the signature claims, so declaring `[a b -> b a]` as `(A 'x 'y -> A 'x 'y)` is an error, and so is declaring `[+ 1]` as `(A 'x -> A 'x)`.

Function Arguments
=====

Whether a variable is a word or a plain value is decided by how it is written, never by what happens to be stored in it. A variable is a word if it is bound directly to a quote, as above, or if it is an argument declared with a function type. Every other variable is a value, and referencing it pushes it, even if it holds a function; the built-in `call` runs a function that is on the stack. These two definitions are equivalent:

    \twice [f : (A -> A) -> f f]
    \twice [f -> call f call f]

An argument has one type throughout the body that receives it. That is enough for `twice`, but not for a function that uses its argument at two different stack depths or at two different types. For that, declare the argument with `forall`, which makes it a polymorphic word inside the body:

    \ap [f : (forall A . A num -> A num) -> f 1 f 2 3]
    \each [f : (forall A 'x . A 'x -> A 'x 'x) -> f 1 f "one"]

    ap [+ 1]
    each [dup]

The caller must then supply a function that is at least that polymorphic. `ap [+ 1]` and `each [x -> x x]` are accepted; `ap [print]` and `each [x -> x 1]` are not. The function has to be supplied as a quote, either a literal or a quote around a polymorphic word (`ap [inc]`), and passed directly: once a quote has been stored in a plain variable or moved by `swap` or `dup` it has a single type and is no longer accepted.

Control Structures
=====

Parles uses quotes (with `[`square brackets`]`) for all delayed or skipped computation, not just producing anonymous functions. The `if` structure, for example, is implemented as a polymorphic function of three arguments: a boolean, a "then" quote, and an "else" quote.

    [hour : num ->
        if hour < 12 [
            print "Good Morning"
        ] [
            print "Good Afternoon"
        ]
    ]

The type of `if` is `(A bool (A -> B) (A -> B) -> B)`.
This could be implemented entirely inside the language, with a custom bool type constructed out of appropriate pair-selecting anonymous function values. While that would be rather inefficient, however, with two closures being generated every time the `if` construct is encountered even though only one of them will ever run, the compiler can recognize references to its built-in `if` function and inline all the code for closures that it knows cannot be called from any other location, resulting in compiled code no different from what you'd get out of a language with a special `if` keyword; this is similar to how the Java compiler handles intrinsic functions.

A future version of the language is planned to include support for continuations, to allow constructing arbitrary control structures in-language.

Booleans
=====

Comparisons produce a `bool`, and so do the words `#t` (true) and `#f` (false). `not`, `and` and `or` combine them:

    \between [lo hi n -> and > n lo < n hi];
    if or between 1 10 n = n 0 [print "small"] [print "large"]

`and` and `or` are ordinary words of type `(A bool bool -> A bool)`, so both of their arguments are evaluated. To skip a computation, put it in a quote and use `if`.

Strings and Formatting
=====

A string literal is written in double quotes and may run over several lines. Inside it a backslash introduces an escape: `\n` (newline), `\t` (tab), `\r` (carriage return), `\0` (the character with code 0), `\"` and `\\`. Any other escape is an error.

String literals use `printf` syntax. A literal with no directives in it is a `str`, and one with directives takes an argument for each of them and produces the formatted `str`:

    print "%d + %d = %d" 1 2 + 1 2;
    print "%-8s|%5d|" "total" 42

The arguments are written after the string in the order of the directives, like the arguments of any other call. The type of `"%s has %d items"` is `(A str num -> A str)`. As far as the type system is concerned such a literal is a word, like `+`: it runs where it is written, and to pass the formatter itself as a function it has to be quoted.

    \describe ["%s has %d items"];
    describe "list" 3

A directive is `%[flags][width][.precision]conversion`.

| Conversion | Argument | Result |
|------------|----------|--------|
| `d`, `i`   | `num`    | decimal |
| `x`, `X`   | `num`    | hexadecimal (two's complement, 64 bits) |
| `o`        | `num`    | octal (likewise) |
| `c`        | `num`    | the character with that code point |
| `s`        | `str`    | the string |

`%%` is a percent sign. The flags are `-` (pad on the right instead of the left), `0` (pad a number with zeros), `+` and space (the sign of a positive `%d`), and `#` (`0x`, `0X` or `0` in front of `%x`, `%X` or `%o`). The width is the least number of characters produced. The precision is the least number of digits of a number, or the greatest number of characters taken from a string. A width or precision of `*` is not supported, and anything else after a `%` is an error, so a literal percent sign must always be doubled.

Comments
=====

`#;` comments out the syntax node that follows it: a word, a number, a string, or a bracketed scope and everything inside it.

    #; foo bar          _comments out_ foo
    #;(foo bar) baz     _comments out_ (foo bar)
    + 1 #; 100 2        _is_ + 1 2

A type declared for the node goes with it (`#; x : num`), and `#;` works inside argument lists and type declarations as well as in code. Two in a row, `#; #; a b`, comment out the two things that follow.

Before an operator (`;`, `|`, `.`, `\`, `!`, `:`, `->`), `#;` comments out the operator alone, and what the operator applied to stays:

    print "a" #; ; print "b"    _is_ print "a" print "b"
    #; \x 5                     _is_ x 5

Whether what is left still makes sense is a separate matter: the second line is now a reference to an `x` that nothing binds. To comment out a whole statement, bracket it: `#;{\x 5}`. Only a closing bracket and the end of the program cannot be commented out, so `[1 #; ]` is an error.

The commented-out text has to consist of tokens with matching brackets, but is not checked otherwise: it may contain unbound words, strings with bad directives, and so on. A string serves as a comment in prose: `#; "This explains the next line."`

Outside of `#;`, the character `#` is an ordinary part of a word, as in `#t`.

Running
=====

There are two implementations. The one in `rust/` is the one being developed; see `rust/README.md`.

    cd rust && cargo build --release
    target/release/parlesc < ../tests/test8.par | target/release/parlesvm

The original implementation needs Python 3 and nothing else. It does not have the sections "Booleans", "Strings and Formatting" and "Comments" above (its strings are plain text with no escapes or directives), and it cannot compile a program of more than a few hundred statements.

    python3 ParlesCompiler.py < tests/test8.par | python3 ParlesVM.py

`python3 ParlesTest.py` runs every program in `tests/` and compares its output with the `.expected` file beside it. `python3 ParlesTypeTest.py` checks inferred types, rejected programs, and results for a table of small programs.