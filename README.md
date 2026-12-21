Parles - A Paren-less Lisp (Sort Of)
=====

Parles is a concatenative programming language, like Factor, Joy, or FORTH. It is a common complaint among non-Lisp lovers that Lisps just have to darn many parentheses. It turns out, however, that if you're willing to introduce a minimal level of static typing into your Lisp (and disallow variadic functions), bracketing information can be fully recovered by the type system without needing to actually type any parentheses.

The implementation is a compiler written in Rust, and again in Parles itself. Both write a program for a custom virtual machine, and both write it as LLVM code, which `clang` makes a program of the system out of; the one in Rust can be built with LLVM to carry, and then makes that program by itself, and so does the one in Parles once it is such a program: one file that compiles Parles, itself included, with no other. The operational semantics were designed in Racket.

Parles still allows you to use parentheses if you want, for purposes of clarity. If parentheses are present, the type system will ensure that nothing _outside_ of the parentheses acts as an argument to anything _inside_ the parentheses. This means you can fully parenthesize your Parles code exactly like you would Scheme, and it will work just the same. If you want, however, you can leave any or all of them out, and just miss out on a little bit of extra type checking (you might run in to problems if you make a typo, but the type checker still manages to find a valid parenthesization that wasn't the one you had in mind!). Parles's parenthesization rules are much broader than Scheme's, though; if you like calling functions like `foo(a, b)` instead of `(foo a b)`, you go right ahead! The type system will just prevent you from doing something confusing like `(foo a) b`.

Because they ensure no outside data dependencies, parentheses in Parles can theoretically be used to indicate opportunities for automatic parallelism. This functionality is not currently implemented, and automatic bracket recovery through the type system could eventually allow for much more aggressive automatic parallelization, but interpreting programmer-written parens as parallelization annotations may be a useful step in improving Parles implementations.

Parentheses in Parles also delimit variable scopes. If you want to mark off scopes without opting-in to the type restrictions of parentheses, or if you just like the look of curly braces, you can use curly braces for that. Inspired by FORTH, square brackets (`[` and `]`) are used to delimit _quotes_- Parles's version of anonymous functions/closures.

Because of row type inference, there is never any need to declare the arguments to a function. Parles is very big on encouraging point-free style! Sometimes, though, you really need variable names for clarity, if nothing else; thus, all three block types (parens, curly braces, and square brackets) provide syntax for binding arguments to variables on entry to that scope. Observe the following two equivalent definitions of an anonymous function that adds together the quotient and modulus of two numbers:

    [x : i64 y : i64 -> + /% x y]
    [+ /%]

In the first case, the presence of the arrow keyword `->` indicates that everything before it should be interpreted as variable bindings ands type declarations. In the second case, the type system knows how many arguments the sum and divmod operators take, and will automatically construct the appropriate signature for the function. Declaring variables this way also allows you to break out of the absolutely-no-external-dependencies parenthesization rule. Because it requires arguments, `(+ /%)` will not typecheck. `(x : i64 y : i64 -> + /% x y)`, however, will. The reasoning here is that, while the language seems to be breaking its own rules by allowing you to make parens take arguments, it's not letting you take any _implicit_ arguments; any arguments to parens must be bound as variables, and we can actually desugar this to

    {x : i64 y : i64 -> (+ /% x y)}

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

The receiver is the one thing written just before the dot: a word, a number, a string, a bracketed scope, or another method call. The dot binds tighter than anything else, so in `+ p.x p.y` the two receivers are `p` and `p`, and the sum is of `x p` and `y p`. Calls chain to the left, `foo.bar.qux` being `qux (bar foo)`, and a receiver that is more than one thing goes in brackets: `(foo.bar baz).qux fred` is `qux (bar foo baz) fred`. The re-writing action of the `.` operator can thus be simply described as swapping the word to its right with the one thing to its left.

(In the original implementation the receiver is everything to the left of the dot, back to the last `;`, `|` or opening bracket.)

Non-Argument Variables
=====

In addition to binding arguments at the beginning of block scopes, Parles has special syntax for binding new variables at arbitrary positions. Binding expressions behave like functions which require one input and produce no outputs, and are written with a `\` followed immediately by a variable name (and type declaration). The character `λ` at the beginning of a word is another way to write the `\`, so `λx 5` is `\x 5`; anywhere after the first character of a word it is an ordinary character, so `aλb` and `xλ` are names like any other (and `\λ` cannot be: no name begins with `λ`). The scope of a variable binding extends over any code that executes after the binding in the same scope. If you only ever write variable bindings at the beginning of a line that ends with a semicolon, it's quite straightforward- the scope extends across all subsequent lines. In other cases, however, variable scope can become quite confusing given all of the re-ordering that may occur.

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

A function that leaves several values can have each of them bound, by writing several bindings before it:

    \remainder \quotient /% 17 5;
    print "%d remainder %d" quotient remainder

Nothing new is needed for this. Each binding is a function which takes one input, and a line runs from its end: `/% 17 5` leaves the quotient on top of the remainder, `\quotient` takes the top of the stack and `\remainder` takes what is on top after that. So the name written last, nearest the value, gets the top of the stack: the names read from the bottom of the stack up, as the types in a signature do, and in the opposite order to the arguments of `{quotient remainder -> ...}`. Any number of bindings can be written this way, with or without type declarations, and every one of them is in scope in the lines that follow the semicolon. The example is equivalent to both of

    /% 17 5; \quotient; \remainder;
    print "%d remainder %d" quotient remainder

    {   quotient ->
        {   remainder ->
            print "%d remainder %d" quotient remainder
        }
    } /% 17 5

If there are fewer values than names, the remaining names take what was already on the stack; if there are more, the others stay there. Code written between two bindings runs between them, so `\sum + 10 \first 1 2;` binds `first` to 1 and then `sum` to 12, and `\b + a \a 1 2;` can use `a` in the value of `b`. Only brackets end the scope of a binding: in `\a {\b 1 2}; ...` there is no `b` after the semicolon.

(In the original implementation, the lines that follow `\a \b f x;` are part of the value of `a`: they can use `b` and cannot use `a`.)

Named Functions
=====

Parles has no special syntax for named functions; named functions are just quotes that have been bound to variables.

    \swap : (A any any -> A any any)
    [a : any b : any -> b a]

Function type signatures include an initial row type variable before the input and output types. These are necessary to include in order to indicate constraints on the types of related functions (like the arguments to `if`, described below). A stack is written from the bottom up: the row variable stands for whatever lies under the values that the function is concerned with, the type written next to it is that of the bottom-most of those values, and the type written last is that of the top of the stack. A signature therefore reads in the opposite order to a call and to an argument list, where the first thing written is the last to be pushed and so is on top: a function called as `label 5 "x"`, written `[n : i64 s : str -> ...]`, takes `(A str i64 -> ...)`. The type declaration is optional; `\swap [a b -> b a]` is given the same type by inference.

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

No type declaration is needed; the type of a recursive word is inferred, and it is just as polymorphic inside its own body as outside. A function whose effect on the stack depends on its argument, such as one that pushes `n` items, has no type and is rejected. So is a word that is applied to its own result when what it takes and leaves depends on the code before it, as `f` is in `\f [c -> if c [f f]]` ("Cannot infer a type for the recursive word(s) f; declare one"): the type that fits it gets bigger with every attempt to find one.

Words that are defined one straight after another, with no other code between the definitions, are also in scope inside each other's quotes, so they can be mutually recursive, and a word may be used by a definition written before it:

    \even [n -> if = n 0 [print "even"] [odd - n 1]];
    \odd [n -> if = n 0 [print "odd"] [even - n 1]];
    even 10

Any other code between two definitions ends the group: in `\f [g]; f; \g [1]` the word `g` is not in scope inside `f`, because `f` could otherwise run before `g` exists. (A word whose type is declared is another matter: see "Declaring the type of a word" below.)

All of this applies only to names bound directly to quotes. One consequence is that such a name cannot be redefined in terms of its previous definition: in `\inc [+ 1]; \inc [inc inc]`, the `inc`s in the second quote are the second word, not the first. (They are not the first because nothing is known to be on the stack there for it to take; see "Overloaded Words" for what a name with two definitions means.) Another is that within a group a word takes precedence over an outer variable of the same name, even in a quote written before the word.

Programs
=====

A program is a sequence of statements, and the ones outside all brackets do one thing only: they bind names. Each of them takes nothing from the stack and leaves nothing on it.

    \limit 10;
    \squares #[1 4 9];
    \square [n -> * n n];
    \remainder \quotient /% 17 5;

    square 4;           _error: it leaves a value_
    \x 1 2;             _error: one of the two values is left_
    \y;                 _error: there is nothing to bind_

What such a statement works out has to be bound: `\name value` takes exactly one value, `\a \b value` two. A statement need not bind anything, so long as it leaves the stack as it found it (`{\t 1; drop t}` is one, and so is a `fail`, which leaves whatever is wanted). Each statement is held to this by itself: what one leaves is not there for the next to bind. Inside brackets nothing changes: a quote, a block and a word take and leave what their types say.

When the statements have all run, the program's `main` is called, if it has one. That is a word called `main`, in scope where the program ends, which can be called on an empty stack with the number of the program's arguments and, on top of it, the arguments themselves, a vector of strings, and leaves a number on top of the stack:

    \main [argv argc ->
        print "%d arguments, the first is %s" argc argv.at 0;
        0]

Its type is `(U i64 (vec str) -> V i64)`, or one that this is an instance of. As in C, the first of the arguments is the name the program was run by, and the number that `main` leaves on top is the exit status of the program. Whatever else it leaves, under the number, is not looked at: `\main [argv argc -> print "done"; [argc]; 0]` prints and ends with status 0, and the quotation is forgotten. A word called `main` that cannot be called like that, because it takes something else or does not leave a number on top, is a word like any other, and is not called; neither is a `main` that is a value and not a word, or one defined inside a bracket. A program without a `main` does nothing when it is run, and ends with status 0: its statements were run when it was compiled (see below). A program has one `main`. Other words can be called `main`: one that cannot be called like that is a word like any other, wherever it is defined. But if more than one of the words called `main` that are in scope where the program ends can be called like that, the program is rejected, whether or not one of them takes just what another takes or is the more specific. A value called `main` hides the words before it.

The statements outside the brackets are the program's _initialisation_, and it is the compiler that runs them. What it writes is not their code but what they made: the values of the names that they bind, and the words that `main` can still call. A compiled program starts at `main`.

So nothing is printed or read there: `print` and `read` are for `main` and for what `main` calls, when the program is run. A word that prints can be defined there, and passed around and stored; it is calling it there that is an error, and such a program is not compiled (`Initialisation error: only main, and what it calls, can print`).

    \greeting "%s, %s!" "hello" "world";    _makes a string: fine_
    \greet [print greeting];                _defines a word: fine_
    greet;                                  _error: it prints_
    \main [argv argc -> greet; 0]

Whatever else would stop a program stops the compiler there with the same words: a division by zero, a position that a vector does not have (`Initialisation error: at: no item 3 in a vector of 3 items`), a `fail` (`Initialisation failed:` and its message). The statements are run, not looked through, so what is found is what happens: a `print` in the branch of an `if` that is not taken is no error, and one in the branch that is taken is.

    \noisy [print "working"; 1];
    \pick [n -> if > n 0 [noisy] [0]];
    \a pick 0;                              _fine: nothing is printed_
    \b pick 1;                              _error_

Three things follow. What is worked out there is worked out once, when the program is compiled, however often it is run: a table that takes a second to build costs the program nothing. Statements that never end are a program that is never compiled, since the compiler runs them for as long as they take. And the compiled program holds the values as they were when the last statement had run, and of those only what `main` can still get at: the code of the statements is not in it, nor is a table that was only looked things up in on the way.

Numbers
-----

The types of numbers are C's: the integers `i8`, `i16`, `i32`, `i64`, `u8`, `u16`, `u32` and `u64`, and the numbers with a fraction `f32` and `f64`. An integer written in a program is of whichever integer type its use needs, and `i64` if nothing says:

    \x 200 : u8
    + x 55                          _255, a u8_
    + x 56                          _stops the program: integer overflow_
    \y 300 : u8                     _error: The number 300 is not a u8: 0 to 255_

A number written with a dot between digits, with an exponent or with both is one with a fraction, `f64` unless its use needs `f32`; an integer is never one, so `+ x 1` with `x : f64` is a type error and `+ x 1.0` is not. The name of a type straight after a number says its type:

    1.5   2.5e-3   1e9   1_000.25   _f64 if nothing says_
    \h 0.1 : f32                     _the nearest f32 to the f64 that 0.1 is_
    42u8   1.5f32   7f64            _a u8, an f32, an f64_
    18446744073709551615u64         _only u64 has it, and it must be said: nothing else makes it one_
    1e999                           _infinity: a number too large is the nearest that there is_

`v.at 0`, `p.x` and `5.neg` are still calls: a dot is part of a number only between digits, after what can begin a number.

Arithmetic and comparison are on two numbers of one type, and there is no silent conversion: `+ x 1` makes the `1` a `u8`, and `+ x y` with `y : i16` is a type error. Integers that leave their type stop the program (below zero too, for the types without a sign), as does division by zero. Numbers with a fraction do as IEEE 754 says and never stop it: `/ 1.0 0.0` is infinity, `/ 0.0 0.0` is no number (a NaN, which `=` finds equal to nothing, itself included), and `= 0.0 -0.0` is true. `/` on integers rounds down and `%` has the sign of the divisor; `%` on numbers with a fraction has it too. `/%` is for integers.

The name of a type is the word that converts to it from any number type, `i64 x` or `x.f32`. An integer becomes the nearest number with a fraction, an `f64` the nearest `f32`. To an integer type, a number with a fraction loses its fraction (`i64 2.9` is 2, `i64 -2.9` is -2), and the program is stopped if the type does not have what is left (`u8 256`, `u8 300.5`, `i64` of infinity or of a NaN). A word such as `\double [x -> + x x]` is a word of one number type, the one its uses give it.

Three more words: `str-f64 s` is the number that a string is written as and, on top of it, whether it is one at all (`\x \ok str-f64 "6.02e23"`; what is read is what can be written in a program, without underscores or the name of a type, and `inf`, `infinity` and `nan`); `f64-bits x` is the 64 bits of an `f64` as a `u64`, and `bits-f64 n` the number of such bits.

The keys of a map are in one order whatever they are: for numbers with a fraction `-0.0` is before `0.0` and they are two keys, and a NaN is a key like any other. See "Number types" in `rust/README.md`.

Declaring the type of a word
-----

`#type name : type` declares the type of a word that is defined, with `\name [...]`, by one of the statements outside the brackets. Such a word is in scope in the whole program, before its definition as well as after it, whatever is written in between. So words that use each other need not be defined one straight after another:

    #type even : (A i64 -> A bool);

    \odd [n -> if = n 0 [#f] [even - n 1]];
    \limit 10;
    \even [n -> if = n 0 [#t] [odd - n 1]];

Like the declaration of a type (see "Declared Types"), it is a statement of its own outside all brackets, may come before or after what it is about, and runs no code. The type must be a function type. Its variables are what the word is polymorphic in, as they are in a signature (`#type swap : (A 'y 'x -> A 'x 'y)`), and it cannot use `any`, since there is nothing to infer a type from where the word is used before it is defined. The definition is checked against the declared type just as it is against a signature written on the definition, and cannot have a signature as well; and everywhere, after the definition too, the word has the declared type and none more general.

A name is declared once, and the word is defined exactly once outside the brackets. A definition of the same name inside a bracket is another word, which hides the declared one there, as an argument or a value of that name does.

Being in scope is not the same as having run. A declared word can be referred to anywhere, but like every variable it has no value until its definition has been reached, and calling it before then is an error, which the compiler finds when it runs the statements (`Initialisation error: a word was called before its definition was reached`):

    #type step : (A i64 -> A i64);
    \walk [n -> if > n 20 [n] [walk step n]];
    \limit walk 0;      _error: step is two statements further on_
    \step [+ 7];

Fragments
-----

Code that is not a program, and may leave what it works out on the stack, is a _fragment_: what is inside a bracket is one, and so is most of what is shown in this document, where `fact 10` stands for itself and not for a statement of a program. A fragment can be compiled and run by itself (`parlesc --fragment`, `parlesvm --fragment`: see "Running"): nothing in it is held to the rules above, the compiler runs none of it, it may print and read where it likes, no `main` is called, and the stack it leaves is shown when it ends, the top first.

Type Variables and Signatures
=====

Inside a type declaration, a row variable is any ordinary name in the first position of a stack. A value type variable is written with a leading apostrophe, and `any` is an anonymous type variable, different at each occurrence, whose meaning is left to inference.

    \swap : (A 'y 'x -> A 'x 'y) [a b -> b a]

A declaration on a word is a signature. The quote must really be as general as the signature claims, so declaring `[a b -> b a]` as `(A 'y 'x -> A 'y 'x)` is an error, and so is declaring `[+ 1]` as `(A 'x -> A 'x)`.

A type can also be declared for a piece of code where it is used, by writing `: type` after it. The code is the one thing before the colon: a word, a number, a string, a bracketed scope or a method call. Such a declaration is checked, and an error if the code does not have the type:

    + 1 (* 2 3) : i64
    "five" : i64                    _error_
    dup : (A i64 -> A i64 i64) 1    dup _, used on a number_
    [+ 1] : (A i64 -> A i64)

A type that is not a function type says what the code leaves: exactly one value of that type, with nothing taken from the stack. A function type is the type of the function, which for code that runs where it is written (a word like `dup`, a block, a method call) is its stack effect, and for a quote, or a variable that holds a function, is the type of that value. The variables of such a declaration stand for whatever fits, so it can say less than is known (`x : any`) but not something false.

Function Arguments
=====

Whether a variable is a word or a plain value is decided by how it is written, never by what happens to be stored in it. A variable is a word if it is bound directly to a quote, as above, or if it is an argument declared with a function type. Every other variable is a value, and referencing it pushes it, even if it holds a function; the built-in `call` runs a function that is on the stack. These two definitions are equivalent:

    \twice [f : (A -> A) -> f f]
    \twice [f -> call f call f]

An argument has one type throughout the body that receives it. That is enough for `twice`, but not for a function that uses its argument at two different stack depths or at two different types. For that, declare the argument with `forall`, which makes it a polymorphic word inside the body:

    \ap [f : (forall A . A i64 -> A i64) -> f 1 f 2 3]
    \each [f : (forall A 'x . A 'x -> A 'x 'x) -> f 1 f "one"]

    ap [+ 1]
    each [dup]

The caller must then supply a function that is at least that polymorphic. `ap [+ 1]` and `each [x -> x x]` are accepted; `ap [print]` and `each [x -> x 1]` are not. The function has to be supplied as a quote, either a literal or a quote around a polymorphic word (`ap [inc]`), and passed directly: once a quote has been stored in a plain variable or moved by `swap` or `dup` it has a single type and is no longer accepted.

The words `∀` and `→` are other ways to write `forall` and `->`, anywhere those can be written: `\ap [f : (∀ A . A i64 → A i64) → f 1 f 2 3]`. Like `->`, each has to stand alone as a word; inside a longer word (`x→`) they are ordinary characters.

Control Structures
=====

Parles uses quotes (with `[`square brackets`]`) for all delayed or skipped computation, not just producing anonymous functions. The `if` structure, for example, is implemented as a polymorphic function of three arguments: a boolean, a "then" quote, and an "else" quote.

    [hour : i64 ->
        if hour < 12 [
            print "Good Morning"
        ] [
            print "Good Afternoon"
        ]
    ]

The type of `if` is `(A (A -> B) (A -> B) bool -> B)`.
This could be implemented entirely inside the language, with a custom bool type constructed out of appropriate pair-selecting anonymous function values. While that would be rather inefficient, however, with two closures being generated every time the `if` construct is encountered even though only one of them will ever run, the compiler can recognize references to its built-in `if` function and inline all the code for closures that it knows cannot be called from any other location, resulting in compiled code no different from what you'd get out of a language with a special `if` keyword; this is similar to how the Java compiler handles intrinsic functions.

A future version of the language is planned to include support for continuations, to allow constructing arbitrary control structures in-language.

Booleans
=====

Comparisons produce a `bool`, and so do the words `#t` (true) and `#f` (false). `not`, `and` and `or` combine them:

    \between [lo hi n -> and > n lo < n hi];
    if or between 1 10 n = n 0 [print "small"] [print "large"]

`and` and `or` are ordinary words of type `(A bool bool -> A bool)`, so both of their arguments are evaluated. To skip a computation, put it in a quote and use `if`.

`<` and `>` compare numbers. `=` compares any two values of the same type, `(A 'x 'x -> A bool)`: numbers, booleans and strings are equal if they are the same; values of a declared type if they were made by the same constructor from equal fields; and functions only if they are one and the same closure, so two quotes written separately are never equal.

Strings and Formatting
=====

A string literal is written in double quotes and may run over several lines. Inside it a backslash introduces an escape: `\n` (newline), `\t` (tab), `\r` (carriage return), `\0` (the character with code 0), `\"` and `\\`. Any other escape is an error.

String literals use `printf` syntax. A literal with no directives in it is a `str`, and one with directives takes an argument for each of them and produces the formatted `str`:

    print "%d + %d = %d" 1 2 + 1 2;
    print "%-8s|%5d|" "total" 42

The arguments are written after the string in the order of the directives, like the arguments of any other call. The type of `"%s has %d items"` is `(A i64 str -> A str)`. As far as the type system is concerned such a literal is a word, like `+`: it runs where it is written, and to pass the formatter itself as a function it has to be quoted.

    \describe ["%s has %d items"];
    describe "list" 3

A directive is `%[flags][width][.precision]conversion`.

| Conversion | Argument | Result |
|------------|----------|--------|
| `d`, `i`   | `i64`    | decimal |
| `x`, `X`   | `i64`    | hexadecimal (two's complement, 64 bits) |
| `o`        | `i64`    | octal (likewise) |
| `c`        | `i64`    | the character with that code point |
| `s`        | `str`    | the string |
| `f`        | `f64`    | decimal, with a fraction: `3.141593` |
| `e`        | `f64`    | decimal, with a fraction and an exponent: `3.141593e+00` |
| `g`        | `f64`    | whichever of the two is shorter, without zeros at the end: `3.14159` |

For `i64` read any integer type, and for `f64` either type of number with a fraction.

`%%` is a percent sign. The flags are `-` (pad on the right instead of the left), `0` (pad a number with zeros), `+` and space (the sign of a positive `%d`), and `#` (`0x`, `0X` or `0` in front of `%x`, `%X` or `%o`). The width is the least number of characters produced. The precision is the least number of digits of an integer, or the greatest number of characters taken from a string; for `%f` and `%e` it is the number of digits after the dot and for `%g` the number of digits that count (6 if it is not written), and with `#` they keep a dot that nothing follows and `%g` its zeros. `%f`, `%e` and `%g` write what C's `printf` writes: the digits of the number itself, rounded at the last one, so `%.17g` writes an `f64` (and `%.9g` an `f32`) so that `str-f64` reads the same number back; `inf` and `nan` for what is no number. A width or precision of `*` is not supported, and anything else after a `%` is an error, so a literal percent sign must always be doubled.

Input, Parts of Strings, and Stopping
=====

`read` is everything the program has not yet read from its input, as one string, so the first `read` is the whole input and any later one is empty. `length` is the number of characters in a string, and `char-at` is the character at a position, counting from 0, as a number: its code point. A character is a whole one whatever it takes to store it, so `length "λx"` is 2.

    \src read;
    print "%d characters, the first is %c" src.length src.char-at 0

Their types are `(A -> A str)`, `(A str -> A i64)` and `(A i64 str -> A i64)`. A position that is not in the string stops the program. Since `and` and `or` run both of their arguments, the test for the end of a string has to be an `if`:

    \at [i -> if < i src.length [src.char-at i] [-1]];

`slice` is the part of a string from one position up to, and not including, another: `slice "hello, world" 7 12`, or `"hello, world".slice 7 12`, is `"world"`. Its type is `(A i64 i64 str -> A str)`. The second position may be the length of the string, and the two may be the same, which gives the empty string; any other positions that are not in the string, or are the wrong way round, stop the program.

    \word [s from to -> if < to s.length [s.slice from to] [s.slice from s.length]]

`"%c"` goes the other way, from a code point to a string, and a format puts strings together: `"%s%s"` joins two.

`fail` stops the program with a message: `fail "line %d: unexpected %s" n word`. Its type is `(A str -> B)`. Since it never returns, what it leaves on the stack can be whatever the code around it needs, and it can stand wherever a value is wanted:

    \head [#match {cons [h t -> h] | nil [fail "head of an empty list"]}]

Declared Types
=====

A program can declare types of its own. A declaration is a statement that begins with `#type`, and gives the type one or more _constructors_, each with its _fields_:

    #type point {x : i64  y : i64};
    #type shape {circle r : i64 | rect w : i64 h : i64 | empty};
    #type (list 'a) {nil | cons 'a (list 'a)};

The constructors are separated by `|`. The first word of each is its name, and after it come its fields, each a type, or a name and a type as in an argument list. If the braces hold named fields and no constructor name, as in `point`, the type is a struct: it has one constructor, called as the type is.

A type can have parameters, written `'a`, `'b`, and so on; it is then written in brackets wherever it is used, with a type for each parameter: `(list i64)`, `(list (list str))`. A declaration may refer to itself, and to types declared before or after it.

Declarations stand outside all brackets. They can be written anywhere in the program, between statements, and count for the whole of it. (`#type name : type`, with a colon after the name, declares not a type but the type of a word: see "Declaring the type of a word" above.) Declaring a type runs no code, so a declaration between two definitions does not keep them from being mutually recursive.

Every name written as a type must be `i64`, `str`, `bool` or a declared type; anything else is an error, in a declaration and in every other place a type can be written.

A constructor is a word, like `+`. It takes its fields as arguments, in the order they were declared, and leaves the value:

    rect 3 4            _a_ shape
    cons 1 cons 2 nil   _a_ (list i64)
    [cons]              _a function:_ (A (list 'a) 'a -> A (list 'a))

The values of declared types cannot be changed. The stack that a program leaves shows them as they would be written with brackets around each: `(cons 1 (cons 2 nil))`.

Structs
-----

A constructor whose fields all have names can also be given them by name, in any order, with `#struct`:

    \p #struct point {y : 4  x : + 1 2};

Each field is given once, as `name : value`, mirroring the declaration. The value is any code that takes nothing from the stack outside it and leaves exactly one value (a block in it cannot bind what is outside it either: `x : {a -> a}` is an error); it runs up to the name of the next field or the closing brace. Like the arguments of a call, the values are worked out from the last one written to the first. (Because a name followed by `:` begins the next field, a word that has a type declared for it cannot stand directly in a value: put it in brackets.)

`#struct` works for any constructor with named fields, not only for a struct's: `#struct rect {h : 2 w : 1}`.

Fields
-----

A named field that every value of a type has, which is to say one that each of the type's constructors declares with the same type, is a word too. It takes a value of the type and leaves the field, so with the `.` operator a field reads as it does in other languages:

    x p                 _is_ 3
    p.x                 _the same_
    + p.x p.y

Being a word like any other, a field is hidden by a variable of the same name: inside `[x -> ...]`, `x` is the argument. A definition of the same name does not hide it; `x` is then that word or the field, whichever fits (see "Overloaded Words").

A field of only some constructors of its type, like `r` above, is not a word. To get at it, match on the value.

Several types may have a field of the same name. The word is then the field of whichever type the value has:

    #type size {x : i64  y : i64};
    + x point 1 2 x size 3 4

Which type that is must follow from the rest of the program. Usually it does. Where it does not, as in a function that is never applied to anything, the compiler says so, and the argument needs a declared type:

    [p -> x p]          _error: which_ x?
    [p : size -> x p]

A function that uses such a field without a declared type works for the one type it turns out to be used with, not for all of them: after `\getx [p -> x p]`, `getx` can be applied to points or to sizes, but not to both.

Matching
-----

`#match` takes a value of a declared type off the stack and runs the code for its constructor:

    \area [#match {
        circle [r -> * 3 * r r]
      | rect   [*]
      | empty  [0]
    }];
    area rect 3 4       _is_ 12

Each _arm_ is the name of a constructor and a quote. The quote is run with the fields of the value on the stack, the first on top, exactly as if they were its arguments: it can bind them, as the first arm does, or leave them where they are for the code in it, as the second does. Apart from the fields, every arm must take the same things from the stack and leave the same things, as the two branches of `if` must. The arms are code of the function they are written in, so they cost no more than the branches of a `switch` would.

Since `#match {...}` is code that takes one value, it can be written wherever a function of one argument could, and the value can come from anywhere:

    #match {nil [0] | cons [h t -> h]} numbers
    numbers | #match {nil [0] | cons [h t -> h]}
    \head [#match {nil [0] | cons [h t -> h]}]

There must be an arm for every constructor of the type, unless the last arm is `#else`. That one is run for all the constructors that have no arm, and what it finds on the stack is the value itself:

    \round [#match {circle [r -> #t] | #else [s -> #f]}]

A recursive type and a recursive word go together:

    \length [#match {nil [0] | cons [h t -> + 1 length t]}];
    \sum [acc -> #match {nil [acc] | cons [h t -> sum + acc h t]}];
    \map [f -> #match {nil [nil] | cons [h t -> cons call f h map f t]}]

A call that is the last thing an arm does, in a function that ends with the `#match`, takes no space on the way, so `sum` goes through a list of any length; the same is true of the branches of `if`.

The words `#type`, `#struct`, `#match` and `#else` are reserved: they cannot be bound as variables. `#;` before one of the first three comments out the whole declaration, struct or match.

Tuples, Vectors and Maps
=====

Three kinds of value are built in and have literals. Each literal is a bracket with a `#` straight before it, and holds code: the code is run, and everything it leaves on the stack is taken off again and made into one value.

    #(1 "one" #t)           _a tuple:_ (tuple i64 str bool)
    #[1 2 3]                _a vector:_ (vec i64)
    #{"one" 1 "two" 2}      _a map:_ (map str i64)

A _tuple_ holds what the code leaves, whatever it is: its type says how many values there are and the type of each. A _vector_ holds any number of values of one type. A _map_ holds keys and the values they stand for: the code leaves a key, its value, the next key, its value, and so on, all the keys of one type and all the values of one type.

The contents are code like any other, so the values can be worked out, and what counts is what is left when the code has run, not how many things were written:

    #[+ 1 2 * 3 4]                      _is_ #[3 12]
    #(/% 17 5)                          _is_ #(3 2)
    \k "key"; #{k 1 "%s2" k 2}          _is_ #{"key" 1 "key2" 2}
    #[#(1 "a") #(2 "b")]                _a_ (vec (tuple i64 str))

The values are in the order in which they are written, which is the order of the stack from the top down: the first value of `#[1 2 3]` is 1. (As everywhere, a `;` inside the brackets moves what is before it to the end.)

Like parentheses, the brackets of a literal keep the code inside from taking anything from the stack outside: `#(+ 1)` is an error. Unlike parentheses they cannot bind arguments: a `->` directly inside them is an error. And how many values the code leaves has to be known where the literal is written: it is part of the type of a tuple, and decides whether a map has a value for every key (`#{1 2 3}` is an error). It usually is known. Where it is not, the compiler says so and a type has to be declared for the code that leaves the values. That happens for a function whose type is not known (`[f -> #(call f)]`), and for a recursive word without a declared type that is called inside a literal in its own definition:

    [f : (A -> A i64 i64) -> #(f)]
    \f [n -> if = n 0 [0] [drop #(f - n 1) n]]             _error: how many does_ f _leave?_
    \f : (A i64 -> A i64) [n -> if = n 0 [0] [drop #(f - n 1) n]]

The empty literals are `#()`, `#[]` and `#{}`. The last two fit any type of item, so a word can stand for them at several types: after `\none [#[]]`, `none` is a `(vec i64)` in one place and a `(vec str)` in another.

The types are written like declared types with parameters: `(vec i64)`, `(map str (vec i64))`, and `(tuple i64 str)` with a type for each value, or `tuple` alone for the empty tuple. `tuple`, `vec` and `map` cannot be declared as types with `#type` (as words they are free: `\map [...]` is fine).

    \names : (map i64 str) #{1 "one" 2 "two"};
    \first [p : (tuple i64 str) -> p]

A value in a literal is a plain value, as it is in a variable: a quote in one has a single type (see "Function Arguments").

These values cannot be changed. `=` compares two of the same type: tuples and vectors are equal if they have equal values in the same places, and maps if they have the same keys with equal values, in whatever order they were written. If a key is given twice in one literal, the one whose code ran last counts, which on one line is the one written first.

Anything can be a key. The stack that a program leaves shows a map in the order of its keys: numbers in their own order, strings by their characters, values of a declared type by their constructors, in the order of the declaration, and then by their fields, and tuples, vectors and maps by their lengths and then by what is in them.

    #{"b" 1 "a" 2}          _is shown as_ #{'a' 2 'b' 1}

`#;` before a literal comments out the whole of it.

Taking them apart
-----

The value at a position of a vector is `at`, with the vector on top and the position under it; positions count from 0, as in a string:

    at #[10 20 30] 1        _is_ 20
    #[10 20 30].at 1        _the same_
    at : (A i64 (vec 'a) -> A 'a)

What a key stands for in a map is `get`, with the map on top and the key under it, and `has` says whether a map has a key:

    \ages #{"ann" 31 "bob" 27};
    ages.get "bob"          _is_ 27
    ages.has "cy"           _is_ #f
    get : (A 'k (map 'k 'v) -> A 'v)
    has : (A 'k (map 'k 'v) -> A bool)

A position that the vector does not have (below 0, or the number of its values and up) stops the program, and so does a key that the map does not have: test with `size` and `has` first where that can happen.

    \find [m k default -> if m.has k [m.get k] [default]];

A map with one more key is `put`, with the map on top, then the key, then what the key is to stand for:

    \more ages.put "cy" 40;
    more.get "cy"           _is_ 40
    ages.has "cy"           _is_ #f
    ages.put "bob" 28       _is_ #{"ann" 31 "bob" 28}
    put : (A 'v 'k (map 'k 'v) -> A (map 'k 'v))

`put` changes nothing: `ages` is the map it was, and what `put` leaves is another map, in which the key stands for the value whether or not it stood for one before. So a table that grows is a map handed on from each step to the next, starting with `#{}`:

    \count [word seen -> seen.put word + 1 if seen.has word [seen.get word] [0]];
    count "a" count "b" count "a" #{}       _is_ #{"a" 2 "b" 1}

The new map shares all but a few of its keys with the old one, so `put`, `get` and `has` take about as long with a million keys as with a thousand.

The items of a tuple have types of their own, so a position in one cannot be worked out by the program: it is part of the word. `#0` is the first item of a tuple, `#1` the second, and so on, and the type of each is the one at that place in the type of the tuple:

    \row #("ann" 31 #[1 2 3]);
    #0 row                  _is_ "ann"
    row.#1                  _is_ 31
    row.#2.at 0             _is_ 1
    #3 row                  _error: the tuple has only 3 items,_ #0 _to_ #2

`size` is the number of values of a vector, of keys of a map, or of items of a tuple:

    size #[10 20 30]        _is_ 3
    ages.size               _is_ 2
    size row                _is_ 3

`size` and the words `#0`, `#1`, ... work on values of more than one type, and what they leave depends on which. Like a field that several declared types have (see "Fields"), each use of one is for the one type that the value turns out to have, and which that is must follow from the rest of the program:

    [v -> size v]                           _error: a tuple, a vector or a map?_
    [v : (vec i64) -> size v]
    [t -> #0 t]                             _error: which tuple?_
    [t : (tuple str i64) -> #0 t]
    \last [v -> v.at - v.size 1]            _fine:_ at _takes a vector_

So a word that only passes its argument to `size` or to `#0` works for the one type it is used with, unless a type is declared for the argument: after `\count [v : (vec 'a) -> size v]`, `count` takes a vector of anything.

These are built-in words, not syntax: a variable, a constructor or a field of the same name is found first, so `\size 5` and a field called `size` are as they would be without them. A definition called `size` is one more word of that name (see "Overloaded Words"): after `\size [s : str -> length s]`, `size` still works on tuples, vectors and maps. Only a `#` followed by a number written as numbers are (`#0`, `#12`, not `#01`) is such a word.

Going through them
-----

A vector or a map is gone through with a _cursor_, a value that stands for a place in it. `iter` is a cursor at the start, `done` says whether a cursor has come to the end, and `next` leaves the key and the value at the cursor's place, the key on top, over a cursor at the place after:

    \c iter #["a" "b"];
    done c                  _is_ #f
    next c                  _leaves_ 0 "a" _and a cursor at_ "b"
    done : (A (cursor 'k 'v) -> A bool)
    next : (A (cursor 'k 'v) -> A (cursor 'k 'v) 'v 'k)

The keys of a vector are its positions, so the cursor of a `(vec 'a)` is a `(cursor i64 'a)`, and that of a `(map 'k 'v)` is a `(cursor 'k 'v)`. A map is gone through in the order of its keys, which is the order it is shown in. `cursor` is a built-in type, as `vec` and `map` are, and cannot be declared with `#type`.

The three things that `next` leaves can be bound by a block after `|`, or one at a time:

    \sum [c acc -> if done c [acc] [next c | {k v rest -> sum rest + acc v}]];
    sum iter #[1 2 3] 0                 _is_ 6
    sum iter #{"a" 5 "b" 6} 0           _is_ 11

    \each [f c -> if done c [] [next c; \k; \v; \rest; call f k v; each f rest]];
    each [name age -> print "%s is %d" name age] iter ages

`next` of a cursor that is at the end stops the program: test with `done` first.

A cursor cannot be changed, any more than what it goes through: `next` leaves another cursor, and the one it was given is where it was, so a place can be kept and gone on from more than once. A cursor goes through the vector or the map that it was made from. A map made from that one with `put` is another map, with cursors of its own. Two cursors are equal if they are as far through equal vectors or equal maps. The stack that a program leaves shows a cursor as the number of places behind it and what it goes through: `<cursor 1 #['a' 'b']>`.

Like `size`, `iter` works on values of more than one type, and each use of it is for the one type that its value turns out to have: `[v -> iter v]` alone is an error, and `[v : (vec 'a) -> iter v]` takes a vector of anything. `done` and `next` take a cursor and nothing else, so they have types like any other word. All three are built-in words, not syntax: a variable, a constructor or a field of the same name is found first.

Overloaded Words
=====

A name can be given to more than one word. Defining a name that is already a word, whether one of your own, a built-in word, a constructor or a field, does not hide that word. The name then stands for all of them, and each use of it means the one that fits what it is used on:

    \show [n : i64 -> "%d" n];
    \show [s : str -> s];
    print show 5;
    print show "five"

    \+ [a : str b : str -> "%s%s" a b];
    + "ab" "cd"                 _is_ abcd
    + 1 2                       _is still_ 3

A word fits a use if what it takes is what is on the stack there. Where several fit, the most specific is meant: the one whose arguments are a special case of the arguments of each of the others.

    \show [x -> "?"];           _takes anything_
    \show [n : i64 -> "%d" n];
    show 5                      _the second_
    show #t                     _the first_

If no word of the name fits, that is an error, and so is a use that several fit of which none is the most specific:

    \f [a : i64 b -> 1];
    \f [a b : i64 -> 2];
    f 1 "x"                     _the first_
    f "x" 1                     _the second_
    f 1 1                       _error: which_ f?

Defining `\f [a : i64 b : i64 -> 3]` as well settles it: that one is a special case of both.

A type written for the use chooses by what that type takes, and nothing else; its variables stand for themselves, so the general word can be asked for where a more specific one would fit:

    show : (A any -> A str) 5   _the first_ show

Words are told apart by what they take. A definition that takes exactly what an earlier word of its name takes replaces that word, whatever the two leave, as a definition always did. But what a word leaves is not ignored: a word whose result cannot be what the use leaves is not a candidate. That only matters where the arguments do not decide, as in `#match {circle [r -> r] | #else [s -> 0]} scale s`, where `s` is an argument of unknown type and only the match says which `scale` it is. A use that its arguments have settled is settled, and if that word's result then does not suit, it is an error.

An argument or a value binding is not a word, and hides every word of its name as before: inside `[show -> ...]`, `show` is the argument.

Which word a use means has to follow from the rest of the program, as with a field that several types have. A use on a value whose type is not known yet waits until it is, and a function with such a use in it works for the one type that it turns out to be used with:

    \disp [x -> print show x];
    disp 5                      _so_ disp _is for numbers_
    disp "five"                 _error_

This is also why a `show` for lists that uses `show` for the items is for lists of one type of item; declare one for each if several are wanted. A use that nothing ever settles takes, at the end of the program, the most specific word that could fit, and is an error if there is none ("Cannot tell which show is meant in disp ...; declare the type of the value").

Words of one name may take different numbers of arguments. The one that takes more is the more specific wherever its arguments are there:

    \area [r -> * 3 * r r];
    \area [w h -> * w h];
    area 3 4                    _is_ 12
    + (area 3) 4                _is_ 31
    + area 3 4                  _the area of 3 by 4, with nothing to add it to_

Only what is known to be on the stack counts, and code in parentheses, in a literal or in a quote cannot count on anything outside it: `(area 3)` is the first word whatever is written after it, and so is the `area` in `\f [area 3]`. The `|` operator has to know how many values the code after it takes, so such a word there needs its type: `4 | area : (A i64 i64 -> A i64) 3`.

Words of one name can use each other and themselves, and need no declared types for it:

    #type tree {leaf i64 | node (list tree)};
    \sum [#match {leaf [n -> n] | node [kids -> sum kids]}];
    \sum [#match {nil [0] | cons [h t -> + sum h sum t]}];
    sum node cons leaf 1 cons leaf 2 nil

What each one takes is found from its own definition: its argument list, what it matches on, the other words it uses. If two definitions say nothing that tells them apart, declare the type of an argument: `\fits [t : shape s -> ...]`.

A word declared with a `forall` argument (see "Function Arguments") can be one of several of its name, but a use of it must then have its type written, since a quote handed to a use that is still waiting has one type like any other value.

The program's `main` is found in the same way among the words called `main` (see "Programs"), and a word whose type is declared with `#type` is one of the words of its name like any other; it is the only one of them that is defined outside all brackets.

Modules
=====

A module keeps the names that its statements bind to itself, except the ones it exports:

    #mod geom {
        #export #type shape {circle r : i64 | rect w : i64 h : i64};
        \pi100 314;
        #export \area [s -> #match {
            circle [r -> / (* pi100 * r r) 100]
          | rect [h w -> * w h]} s];
    };

    \main [argv argc ->
        print "%d" geom::area geom::circle 2;
        print "%d" geom::pi100;         _error: Unbound word: geom::pi100_
        0]

`#mod name { ... }` is a statement of its own, outside all brackets, like the declaration of a type. Between its braces are statements, which are held to what the statements of a program are held to (see "Programs"), and they run where they are written, among the statements around the module: a module is a matter of names and of nothing else. Inside the braces a binding is known by its name. After the closing brace the bindings whose statements begin with `#export` are known as `name::binding`, and the others are not known at all.

`module::name` is one word: two colons with something written straight before and after them are part of a word, and every other colon declares a type, as before (`x : i64`, and `x:i64`). Such a name can be written wherever something is referred to: as a word, after a dot (`c.geom::area`), as a type (`s : geom::shape`), as the constructor of a `#struct` or of an arm of a `#match`. It cannot be bound: no variable, argument, type, constructor or field is called `a::b`, and so no variable can hide a name of that kind.

What `#export` can be written before is

- a binding, of a word or of a value: `#export \area [...]`; and of several, `#export \rem \quot /% 17 5`, which are all exported;
- the declaration of a type, `#export #type shape {...}`, which exports the type, its constructors and its fields, as `geom::shape`, `geom::circle`, `geom::r`;
- a module, and an import: see below.

A module sees the names of the code around it, as a block does, those bound before it and the words that the code around it declares types for (see "Declaring the type of a word"). What it declares itself, with `#type`, is known in the whole of it, before the declaration as well as after it, and inside the modules written in it: a type, with its constructors and fields, belongs to the module that declares it, two modules can each have a `shape`, and a word whose type a module declares is defined by a statement of that module. A type that is not exported can still be what an exported word takes or leaves; code outside the module can then hand such values around, and can neither name the type nor make or take apart a value of it:

    #mod stack {
        #type (stack 'a) {empty | push 'a (stack 'a)};
        #export \new [empty];
        #export \add [x s -> push x s];
        #export \top [#match {push [x s -> x] | empty [fail "an empty stack"]}];
    };
    \two stack::add 2 stack::add 1 stack::new;      _fine_
    \three push 3 two;                              _error: Unbound word: push_

Where a module binds a name more than once, what it exports under the name is what the name means where the module ends, as far as that is exported. So several exported words of one name are all `module::name`, a use of which means one of them by what it is given (see "Overloaded Words"); and a value hides the words bound before it there as it does everywhere. Of two exported words that take the same, the one that the module bound last is the one meant outside it, as inside.

A name that is bound again to the value it means already keeps what it was: the binding hides nothing, and the name is exported if it was before or is now. So a module that gets a value of its own back from a module inside it, `#export \v 4; #mod inner {#export v}; #import inner`, still exports it. (This is for a value that is all the name means. One that hides something else, a word or another value, is exported or not as it is bound then; and a word that was hidden and comes into scope again likewise.)

Modules in modules
-----

A module can be written in a module, and exported from it; outside, what it exports is then reached through both names:

    #mod outer {
        #export #mod inner {#export \w [* 2]};
        #mod hidden {#export \z 1};
        #export \y + hidden::z 1;
    };
    outer::inner::w 4       _8_
    outer::y                _2_
    outer::hidden::z        _error_

Importing
-----

`#import module` brings everything that a module exports into scope under its own names, from the next statement on: the words, the values, the types with what belongs to them, and the modules. `#import module as name` brings it into scope as `name::` and whatever it is called, and under no other name. Both are statements of their own, outside all brackets, and what they bring in is in scope to the end of the module that the statement is in, or of the file.

    #import geom;                   area circle 2
    #import geom as g;              g::area g::circle 2
    #import outer::inner;           w 4
    #import outer;                  inner::w 4

An import does what binding the names where it stands would do. So an imported word is one more word of its name: with the program's own words of that name, and with a built-in one, a use means the one that takes what it is given, and a definition written after the import that takes the same hides the imported one. An imported value hides the words of its name before it. There is one thing an import does that a binding does not: two imports that both bring a word of one name which takes the same do not hide one another, and a use that would mean one of them is an error, which says which imports they are. Until the name is used, nothing is wrong, and `as` gives each a name of its own:

    #mod a {#export \show [n : i64 -> "a%d" n]};
    #mod b {#export \show [n : i64 -> "b%d" n]};
    #import a;
    #import b;
    show 5          _error: #import a and #import b both bring in one of type (R i64 -> R str)_
    a::show 5       _fine_

An import that is repeated has no effect. What an import of a module has brought into a module (or into the program's own statements), another import of the same module there does not bring again under the same name, whatever was bound in between: after `#import geom; \area [...]; #import geom` the program's own `area` is still the one that hides `geom`'s, and after `#import geom; \pi 3; #import geom` `pi` is 3. The names are what counts: `#import geom {area}; #import geom` brings the rest with the second, and `#import geom as g; #import geom` brings each thing under two names. The one thing a repeated import can add is `#export`: after `#import geom; #export #import geom` the module exports what the first import brought, as far as the names still mean that. An import of the same module inside another module is another import.

Types and constructors are not chosen among by what they are given, so there it is the import that is the error: a module has one type of a name and one constructor of a name, whether it declares them or imports them. (Fields are words: two types that are imported can each have an `x`.)

A list in braces after the module says what to bring in, and nothing else is; each name is something that the module exports. A type that is listed is the type alone, without its constructors and fields, which are names of their own:

    #import geom {area circle};         area circle 2       _but no_ rect
    #import geom {shape} as g;          \f [s : g::shape -> ...]

What an import brings in is not exported from where it stands. To pass it on, write `#export` before the import; or list names after `#export` in a statement of its own, which exports each of them, with what it means there, under the last part of its name. A module that is listed is exported with all that is in it.

    #mod shapes {
        #export #import geom {area};    _shapes::area_
        #import text as t;
        \scale 3;
        #export t::show scale t;        _shapes::show, shapes::scale, shapes::t::..._
    };

Files
-----

A file is a module: its statements outside all brackets are the module's, and `#export` says what a file that imports it gets. `#import geom` means the module `geom`, if there is one in scope, and otherwise the file `geom.par` beside the file that the import is in; a string is always a file, by its path from there (`#import "lib/geom.par"`, `#import "../common.par" as c`). Everything said above of importing a module is so of a file, and `#import geom::fmt` is the module `fmt` that the file exports.

A file sees nothing of the files that import it: only the built-in words and what it imports itself. However many imports name it, by whatever paths and under whatever names, it is read once, and its statements run once, before the statements of the first file that imports it. Files that import each other, directly or through others, are an error.

`#export` in the file that is compiled says nothing, since nothing imports it; so a file can be a program and something to import. Its `main` is then its own business: a program has one `main` (see "Programs"), which is found by that name where the file that is compiled ends, so the `main` of an imported file counts only if the file exports it and the import brings it in under that name.

    _geom.par_
    #export #type shape {circle r : i64 | rect w : i64 h : i64};
    #export \area [...];
    \main [argv argc -> print "%d" area circle 1; 0]       _when geom.par is the program_

    _draw.par_
    #import geom;
    \main [argv argc -> print "%d" area rect 3 4; 0]

The compiler reads the files that a program imports and writes one program: `parlesc draw.par` (see "Running"). `read-file`, of type `(A str -> A str)`, is what there is for a program to do the same: what is in the file of that name, as a string. Like `read` it is for `main` and what `main` calls, and a file that cannot be read stops the program.

Calling C
=====

A _foreign word_ is a word that is a C function. It has a declared type and no body:

    #library "m";
    #foreign pow    : (A f64 f64 -> A f64);
    #foreign ldexp  : (A i32 f64 -> A f64);
    #foreign getenv : (A str -> A str);
    #foreign c-write "write" : (A u64 str i32 -> A i64);
    #foreign printf : (A f64 ... str -> A i32);

    \main [argv argc ->
        print "%g %g" (pow 2.0 10.0) ldexp 1.5 4;
        drop printf "%%.3f seconds\n" 2.5;
        0]

The type is written as every type is, the top of the stack last, and C's first parameter is the top of the stack; so a call reads as it does in C, `ldexp x exp` for `double ldexp(double x, int exp)`, and the type lists the parameters the other way round, `(A i32 f64 -> A f64)`. A string after the name is the name that C has for the function, where that is not the name of the word (C names that Parles has taken, such as `read`). The two rows are the same and there is at most one result.

| Parles | C |
|---|---|
| `i8` ... `u64` | `int8_t` ... `uint64_t` (`int` is `i32`; `long` and `size_t` are `i64` and `u64` on Linux) |
| `f32`, `f64` | `float`, `double` |
| `bool` | `bool` |
| `str`, given | `const char *`: a copy that ends in a 0, there until the function returns; a string with a 0 character in it stops the program |
| `str`, given back | `char *` that C keeps: it is copied; a null pointer, or bytes that are not UTF-8, stop the program |
| `(ptr u8)`, `(ptr (ptr i32))`, `(ptr 'a)` | any pointer: the address (see "Pointers" below) |
| `(A i32 i32 -> A i32)`, taken only | a pointer to a function: C calls a function of the program (see "Functions that C calls" below) |
| no result | `void` |

`...` stands where C's own `...` is: after it (nearer the top) are the parameters that C names, before it one shape of what follows, of the types `i32 i64 u32 u64 f64 str` and pointers (C would make anything smaller one of these). Another shape is another foreign word of the same C function, which can have the same name, as any two words of different types can (see "Overloaded Words"):

    #foreign printf : (A ... str -> A i32);
    #foreign printf : (A i64 str ... str -> A i32);

(A percent sign in a format for C is written twice: a string with a directive in it is a format of Parles.)

`#library "name";` says that the program needs the library `libname`: the shared library, or its archive if there is no shared one. `#library static "name";` asks for the archive, and a name with a `/` in it, or that ends in `.a` or `.so`, is a file, looked for from the file it is written in as an import is. A library counts for the whole program wherever it is written. The C library and `libm` need no statement.

A foreign word is a definition like any other: it is in scope from its statement on, belongs to the module it is written in, and is exported with `#export #foreign ...`. It cannot be called before `main` is (`Initialisation error: only main, and what it calls, can call C functions`): the compiler runs what is outside the brackets, and what a C function did there could not be written into the program. `errno`, of type `(A -> A i32)`, is C's `errno` as the last call of a foreign word left it.

Where a library is looked for: `parlesvm` loads the shared library when the program first calls a C function, from the directories that the environment variable `PARLES_LIBRARY_PATH` names (separated by colons) and then from the system's; `parlesc -o` links the program with it, looking in the same places; and with `parlesc --llvm` the libraries are named to `clang` as for a C program (`-lname`). `parlesvm` calls C on x86-64 Linux only, for now.

How a program of the system is linked can be said when it is compiled, with `-o` (and with `--llvm`, where it is written at the head of the code for whoever links it):

    parlesc -L lib -o draw draw.par                         _look for libraries in lib first_
    parlesc --static-library z -o draw draw.par             _libz from its archive, whatever the program says_
    parlesc -static -o draw draw.par                        _no shared library at all: the C library's archive too_
    parlesc --shared-library lib/libfoo.a -o lib/libfoo.so  _a shared library of an archive, for parlesvm_

A program made with `-static` is one file that needs nothing of the system it runs on; every library that it names must then have an archive, and a program that makes programs (one that uses `native`) cannot be made that way. `parlesvm` loads shared libraries only: for a library that there is only an archive of, the last line makes the shared library, if the archive was compiled to be put in one (`-fPIC`). The compiler in Parles takes `-L`, `--static-library` and `-static` as `parlesc` does, after the name of the program.

Nothing checks that the type is the function's: the compiler does not read C. A wrong one is what a wrong prototype is in C, and the program may be stopped by the system with no message of its own. See "Foreign words" in `rust/README.md`, and `ffi-design.md`.

Pointers
-----

`(ptr u8)` is the type of a pointer to a `u8`: an address of C's. What a pointer points to is a number of any type, another pointer, or a struct of C's (see "Structs of C" below). The words on pointers are as unsafe as C is: nothing knows what is at an address, or whether anything is.

    #foreign frexp : (A (ptr i32) f64 -> A f64);

    \main [argv argc ->
        \e (alloc 1) : (ptr i32);       _room for one i32, from C's malloc, all zero_
        \m frexp 40.0 e;
        print "%g %d" m e.load;         _0.625 6_
        free e;
        0]

| Word | Type | |
|---|---|---|
| `null` | `(A -> A (ptr 'a))` | the null pointer; `= p null` asks whether `p` is |
| `alloc` | `(A i64 -> A (ptr 'a))` | room for so many items, all zero, from C's `malloc` |
| `free` | `(A (ptr 'a) -> A)` | C's `free`; what C allocated is freed with it too |
| `load` | `(A (ptr 'a) -> A 'a)` | what is at the pointer: `p.load` |
| `store` | `(A 'a (ptr 'a) -> A)` | writes it: `p.store 5` |
| `offset` | `(A i64 (ptr 'a) -> A (ptr 'a))` | `p.offset n` is C's `p + n`: so many items on |
| `cast` | `(A (ptr 'a) -> A (ptr 'b))` | the same address, as a pointer to something else |
| `address`, `pointer` | `(A (ptr 'a) -> A u64)`, `(A u64 -> A (ptr 'a))` | the address as a number, and back |
| `item-size` | `(A (ptr 'a) -> A i64)` | how many bytes what it points to is: C's `sizeof *p` |
| `ptr-str` | `(A (ptr u8) -> A str)` | the string of C's that is there, up to its 0 byte, copied |
| `ptr-str-n` | `(A i64 (ptr u8) -> A str)` | the same for so many bytes: `p.ptr-str-n 5` |
| `str-ptr` | `(A str -> A (ptr u8))` | a copy of the string as C has strings, from `malloc`: to be freed |
| `byte-length` | `(A str -> A i64)` | how many bytes the string is as UTF-8 (`length` counts characters) |

`load`, `store`, `alloc`, `offset` and `item-size` need to know what the pointer points to, and that has to be known from the code where the word is used: `\get [p -> load p]` is refused (`load: the type of what the pointer points to is not known here; say it, as in (alloc 16) : (ptr u8)`), and `\get [p : (ptr u8) -> load p]` is not; `\b alloc 4; b.store 5u8` says it by what is stored. A number that nothing else settles is an `i64`, there as anywhere.

`load`, `store`, `ptr-str` and `ptr-str-n` stop the program at a null pointer; any other address they take on trust. A `str` that a foreign word gives back is copied and never freed; where C says who frees, or may give a null pointer, declare the result `(ptr u8)` and read it with `ptr-str`.

Before `main` is called there are no pointers but `null`: `cast`, `item-size` and `byte-length` can be used there, and each of the other words is an error (`Initialisation error: only main, and what it calls, can alloc`).

Functions that C calls
-----

Where a C function takes a pointer to a function, the foreign word takes a function, and its type says so with a function type among what the word takes:

    #foreign qsort  : (A (A (ptr i32) (ptr i32) -> A i32) u64 u64 (ptr i32) -> A);
    #foreign signal : (A kept (A i32 -> A) i32 -> A (ptr u8));

    \compare [a b -> - a.load b.load];

    \main [argv argc ->
        \xs (alloc 100) : (ptr i32);
        qsort xs 100 4 [compare];                           _a word_
        \sign -1;
        qsort xs 100 4 [a b -> * sign - a.load b.load];     _a closure, with the variables it uses_
        drop signal 10 [n -> print "signal %d" n];
        0]

The function type is written as any is, on one stack and with at most one result, and C's first parameter is the top of the stack, as for the foreign word itself: the first argument of the quotation is C's first. What it takes and gives are numbers, pointers and `bool`, and a `str` taken (C's string is copied for it). Any function of that type can be given: a word in a quote, a quotation written there, a closure.

How long C can call it is said by the type. A function written plainly is for the call that it is given to: when the C function returns, C has no use for it, and if C calls it after that the program is stopped (`a C function called a function of the program that it was given for one call only, after that call`). `kept` before the function type says that C keeps it (a handler, something called back from a loop of events): it then stays for the rest of the run, and the same closure kept again is the same function to C. There is no limit on how many functions C holds at a time, or keeps.

A function of the program runs when C calls it, in the middle of the C function, and what it prints comes where it should. If it stops the program (`fail`, a division by zero), the program stops: a compiled one at once, and on `parlesvm` when the C function returns, with nothing more of the program run for C in between. C must call it from where the program called C: not from another thread, and not after `main` has ended.

Structs of C
-----

    #foreign #struct timeval {tv_sec : i64  tv_usec : i64};
    #foreign #struct rect {origin : point  extent : point  tag : (array u8 16)  next : (ptr rect)};
    #foreign #struct file {};
    #foreign gettimeofday : (A (ptr u8) (ptr timeval) -> A i32);

    \main [argv argc ->
        \tv (alloc 1) : (ptr timeval);
        drop gettimeofday tv null;
        print "%d.%06d" tv.tv_sec.load tv.tv_usec.load;
        free tv;
        0]

`#foreign #struct` says how a struct of C's is laid out. It is not a kind of value: there are no values of the type `timeval`, only pointers to one, `(ptr timeval)`, and `timeval` is no word. The fields are written in C's order, each with its type: a number type, a pointer, a foreign struct (which is then inside this one, as in C), or `(array type count)`, as many of the type one after another. A struct with no fields is one that C does not show the inside of: it can be pointed at and nothing more (`(ptr file)` for C's `FILE *`).

The name of a field is a word on a pointer to the struct, and what it leaves is a pointer to the field: `tv.tv_sec` is a `(ptr i64)`, so `tv.tv_sec.load` reads the field and `tv.tv_sec.store 5` writes it; `r.origin.x.load` reaches into a struct inside; and the word of a field that is an array leaves a pointer to its first item, so `(r.tag.offset 3).load` is `tag[3]`. Several structs can have a field of one name: which is meant is told from the type of the pointer, as for any words of one name. `alloc`, `offset` and `item-size` count in whole structs (`(alloc 10) : (ptr rect)` is room for ten, `rs.offset 2` is the third, `item-size rs` is C's `sizeof (struct rect)`); `load` and `store` are for numbers and pointers only.

The layout is C's for machines of 64 bits: each field is at the next place that is a multiple of what its type needs (for a number its size, for a pointer 8, for an array what an item needs, for a struct inside the most that any of its fields needs), and the size of the struct is a multiple of the most that any field needs. Unions, bit-fields and packed structs cannot be said. A struct is given to C and had from it by pointer only: a C function that takes or gives a struct itself needs a few lines of C around it.

A struct is declared outside all brackets, like a type; it belongs to the module it is written in, and `#export #foreign #struct` exports the type and the words of the fields.

Comments
=====

`#;` comments out the syntax node that follows it: a word, a number, a string, or a bracketed scope and everything inside it.

    #; foo bar          _comments out_ foo
    #;(foo bar) baz     _comments out_ (foo bar)
    + 1 #; 100 2        _is_ + 1 2

A type declared for the node goes with it (`#; x : i64`), and `#;` works inside argument lists and type declarations as well as in code. A module goes as a whole (`#; #mod m {...}`), and so does an import; `#;` before `#export` comments out the `#export` together with the module, the import or the declaration of a type that it is written before, and before a binding or a list of names the `#export` alone, so that `#; #export \x 1` binds an `x` that is not exported. Two in a row, `#; #; a b`, comment out the two things that follow.

Before an operator (`;`, `|`, `.`, `\` or `λ`, `!`, `:`, `->` or `→`), `#;` comments out the operator alone, and what the operator applied to stays:

    print "a" #; ; print "b"    _is_ print "a" print "b"
    #; \x 5                     _is_ x 5

Whether what is left still makes sense is a separate matter: the second line is now a reference to an `x` that nothing binds. To comment out a whole statement, bracket it: `#;{\x 5}`. Only a closing bracket and the end of the program cannot be commented out, so `[1 #; ]` is an error.

The commented-out text has to consist of tokens with matching brackets, but is not checked otherwise: it may contain unbound words, strings with bad directives, and so on. A string serves as a comment in prose: `#; "This explains the next line."`

Outside of `#;` and the brackets of literals (`#(`, `#[` and `#{`, where the `#` is all there is of the word before the bracket), the character `#` is an ordinary part of a word, as in `#t`.

Running
=====

The implementation is in `rust/`; see `rust/README.md`.

    cd rust && cargo build --release
    target/release/parlesc tests/programs/scan.par > scan.code
    target/release/parlesvm scan.code tests/programs/scan.input

`parlesc` compiles a program, with the files that it imports, which are looked for from where the program is (see "Modules"), into one compiled program, and `parlesvm program [input [argument ...]]` runs it: what the program reads with `read` is the file named after it (`-`, or nothing, is standard input), and its `main` is given everything on the command line from the name of the program on, so that the name of the program is argument 0 and that of the input argument 1. What the program prints is all that is printed, and the exit status is the number that `main` leaves.

    target/release/parlesc tests/programs/args.par > args.code
    target/release/parlesvm args.code - alpha beta; echo $?

The message of `fail` goes to standard error, and the exit status is then 1; so does the machine's own message when it has to stop a program (`VM: division by zero`). What stops a program in its statements outside all brackets stops `parlesc`, which runs them, in the same way (`Initialisation error: division by zero`, `Initialisation failed:` and the message of a `fail`), and nothing is compiled.

A fragment (see "Fragments" above) is compiled and run by giving both `--fragment` as the first argument. The machine then prints the stack that is left, the top first, as `Final Stack: [...]`:

    echo '\fact [n -> if = n 0 [1] [* n fact - n 1]]; fact 10' |
        target/release/parlesc --fragment | target/release/parlesvm --fragment

The compiler is also written in Parles itself: `selfhost/parlesc.par` is a program whose `main` reads a program from its input and prints the compiled program, the same text that `parlesc` writes for it, or stops with the same message. An argument `--fragment` after the name of the input makes it compile a fragment. The files that the program imports are looked for from the name of the input, and read with `read-file`. Compiled by `parlesc`, it compiles itself to the text it was run from:

    target/release/parlesc ../selfhost/parlesc.par > parlesc.code
    target/release/parlesvm parlesc.code tests/programs/scan.par > scan.code
    target/release/parlesvm parlesc.code ../tests/test8.par --fragment > test8.code
    target/release/parlesvm parlesc.code ../selfhost/parlesc.par > again.code

(`again.code` is `parlesc.code`.) See "The compiler in Parles" in `rust/README.md`.

A program can also be compiled to a program of the system, by way of LLVM. With `--llvm`, `parlesc` writes the program as LLVM code (the text form, for LLVM 18 or later), which `clang` compiles and links with the library that `cargo build` makes beside the binaries:

    target/release/parlesc --llvm tests/programs/scan.par > scan.ll
    clang -O1 -Wno-override-module scan.ll target/release/libparles.a -o scan -lpthread -ldl -lm
    ./scan tests/programs/scan.input

Or the compiler does all of it. Built with the feature `native` (`cargo build --release --features native`, which needs LLVM 18 or later and a C++ compiler on the machine that builds it), `parlesc` has LLVM, LLVM's linker and the library in it, and `-o` makes the program with no other program and no other file of Parles:

    target/release/parlesc -o scan tests/programs/scan.par
    ./scan tests/programs/scan.input

`-O0` to `-O3` are as for `clang` (`-O1` if none is given), and `-c` writes the object file only. The code is the same either way: the object file is, to the byte, the one that `clang` writes. This is for Linux so far.

A Parles program can do the same, and the compiler in Parles does. Three words are for it. `capture`, of type `(A -> A)`, has what the program prints from then on kept and not written; `captured`, of type `(A -> A str)`, is what was kept, every line with its end, and what is printed after it is written again. `native`, of type `(A bool i64 str str str -> A str)`, makes a program of LLVM code: `native file code name level linked` writes the program `file` of the code `code`, which goes by `name`, as fast as `level` says (0 to 3), or the object file if `linked` is false, and leaves the empty string, or why it could not. Like `print`, the three are for `main` and what it calls. A program that uses `native` is given what programs are made with when `parlesc -o` makes it, and is that much larger (49 megabytes); on the machine, and in a program that `clang` made, `native` says that there is nothing to make programs with. So:

    target/release/parlesc -o parlesc-in-parles ../selfhost/parlesc.par
    ./parlesc-in-parles tests/programs/scan.par -o scan
    ./parlesc-in-parles ../selfhost/parlesc.par -o again

`parlesc-in-parles` is the compiler written in Parles as one file, which needs no `parlesc`, no `parlesvm`, no `clang` and no LLVM on the machine. It takes `-o`, `-c` and `-O0` to `-O3` after the name of its input; `scan` is, to the byte, the program that `parlesc -o` makes, and `again` is `parlesc-in-parles`, to the byte.

The program that comes of it takes the arguments that `parlesvm` takes after the name of the program, and does what the machine does with the program, to the letter, but for two things: when it has to be stopped, the message begins `Run-time error:` and not `VM:`; and its calls are on a stack of a fixed size (1024 megabytes, or as many as the environment variable `PARLES_STACK` says), so a program that calls deeper than that is stopped (`Run-time error: the stack of calls is full`). A fragment is compiled the same way (`parlesc --fragment --llvm`), and prints the stack it leaves. With `-O1` the code does the work of the stack, of numbers and of variables by itself, and calls the library for the rest; with `-O0` it calls for everything, and `clang` is done in a tenth of the time. The compiler in Parles writes the same LLVM code, byte for byte, when `--llvm` follows the name of its input, and so it can be made a program of the system too. See "LLVM code" in `rust/README.md` for the form of the code, for the libraries to link with on other systems, for what the compiler with LLVM in it needs and does, and for what was measured.

The first implementation of Parles, in Python, is no longer here: it is in the history of the repository. The files in `tests/` are the fragments that it had.
