//! Structural matching of Python patterns against Python source.
//!
//! Each test is a pattern, some source, and the text of every match in source order, so a case
//! reads as what it asserts: operators that differ only in the token between children, comments
//! and whitespace that take no part, holes inside strings, each kind of hole, a name used twice,
//! a match inside a match, a string's content, redundant parentheses, and runs of statements
//! that stay in one block.

use quaffed_python::{PatternError, compile_pattern, parse_module};
use quaffed_syntax::{find, find_captured};

/// The text of every match of `pattern` in `source`, parsed as a module.
fn matches(pattern: &str, source: &str) -> Vec<String> {
    let pattern = compile_pattern(pattern).unwrap_or_else(|err| panic!("{pattern:?}: {err}"));
    let arena = parse_module(source).unwrap_or_else(|err| panic!("{source:?}: {err}"));
    find(&pattern, &arena)
        .into_iter()
        .map(|m| source[m.range].to_owned())
        .collect()
}

fn none() -> Vec<String> {
    Vec::new()
}

#[test]
fn an_operator_is_part_of_the_shape() {
    assert_eq!(matches("$a + $b", "x - y\n"), none());
    assert_eq!(matches("$a + $b", "x + y\n"), ["x + y"]);
    assert_eq!(matches("$a < $b", "a > b\n"), none());
    assert_eq!(matches("$a < $b", "a < b\n"), ["a < b"]);
    assert_eq!(matches("not $a", "-a\n"), none());
    assert_eq!(matches("not $a", "not a\n"), ["not a"]);
}

#[test]
fn comments_and_whitespace_between_children_take_no_part() {
    assert_eq!(
        matches("f($a, $b)", "f( x ,  # why\n    y )\n"),
        ["f( x ,  # why\n    y )"]
    );
    assert_eq!(matches("x+1", "x  +  1\n"), ["x  +  1"]);
    assert_eq!(
        matches("if $c:\n    $b\n", "if ready:  # c\n\n    go()\n"),
        ["if ready:  # c\n\n    go()"]
    );
}

#[test]
fn redundant_parentheses_take_no_part_but_structural_ones_do() {
    assert_eq!(matches("f($a)", "f((x))\n"), ["f((x))"]);
    assert_eq!(matches("f(x)", "f(((x)))\n"), ["f(((x)))"]);
    assert_eq!(matches("$a + $b", "(x) + (y)\n"), ["(x) + (y)"]);
    // (a + b) * c and a + b * c are different trees.
    assert_eq!(matches("($a + $b) * $c", "a + b * c\n"), none());
    assert_eq!(matches("($a + $b) * $c", "(a + b) * c\n"), ["(a + b) * c"]);
    // A call's own parentheses are its arguments', never redundant.
    assert_eq!(matches("f()", "f()\n"), ["f()"]);
    assert_eq!(matches("f()", "f(x)\n"), none());
    // A tuple passed as one argument is still one argument: f((a, b)) is not f(a, b).
    assert_eq!(matches("f($x, $y)", "f((a, b))\n"), none());
    assert_eq!(matches("f(($x, $y))", "f(a, b)\n"), none());
}

#[test]
fn a_tuples_or_generators_own_parentheses_take_no_part() {
    // One tree to CPython, so one shape: the parentheses are only how it is written.
    assert_eq!(
        matches("return $a, $b", "return a, b\nreturn (a, b)\n"),
        ["return a, b", "return (a, b)"]
    );
    assert_eq!(
        matches(
            "for $x in ($a, $b):\n    pass\n",
            "for i in a, b:\n    pass\n"
        ),
        ["for i in a, b:\n    pass"]
    );
    assert_eq!(
        matches("h($q for $q in $r)", "h(q for q in r)\nh((q for q in r))\n"),
        ["h(q for q in r)", "h((q for q in r))"]
    );
    // And a name bound to one compares equal to the other, as a tuple assigned and returned.
    assert_eq!(
        matches("$x = $y\nreturn $x\n", "a, b = f()\nreturn (a, b)\n"),
        ["a, b = f()\nreturn (a, b)"]
    );
    // An empty tuple's parentheses are all there is of it.
    assert_eq!(matches("f(())", "f(())\nf(x)\n"), ["f(())"]);
}

#[test]
fn redundant_parentheses_round_a_case_pattern_take_no_part() {
    let source = "match x:\n    case (0 as z):\n        pass\n\
                  match x:\n    case 0 as z:\n        pass\n\
                  match x:\n    case (0):\n        pass\n";
    let first = "match x:\n    case (0 as z):\n        pass";
    let second = "match x:\n    case 0 as z:\n        pass";
    let third = "match x:\n    case (0):\n        pass";
    assert_eq!(
        matches("match $v:\n    case 0 as z:\n        $...\n", source),
        [first, second]
    );
    assert_eq!(
        matches("match $v:\n    case 0:\n        $...\n", source),
        [third]
    );
    assert_eq!(
        matches("match $v:\n    case $p:\n        $...\n", source),
        [first, second, third]
    );
    // Inside other patterns too, and however many pairs.
    let nested = "match x:\n    case [((a)), (b | c)] | {\"k\": (d)} | P(k=(e)):\n        pass\n";
    assert_eq!(
        matches(
            "match $v:\n    case [a, b | c] | {\"k\": d} | P(k=e):\n        pass\n",
            nested
        ),
        [nested.trim_end()]
    );
}

#[test]
fn a_class_patterns_own_parentheses_take_part() {
    // A trailing comma keeps the argument list's closing parenthesis from being taken for one
    // round `a`, so these hold only while the list's own parentheses are kept on both sides.
    assert_eq!(
        matches(
            "match x:\n    case P(a):\n        pass\n",
            "match x:\n    case P(a,):\n        pass\nmatch x:\n    case P((a),):\n        pass\n"
        ),
        [
            "match x:\n    case P(a,):\n        pass",
            "match x:\n    case P((a),):\n        pass"
        ]
    );
    // `P(a)` has one positional pattern, `P((a))` the same one in redundant parentheses.
    assert_eq!(
        matches(
            "match x:\n    case P(a):\n        pass\n",
            "match x:\n    case P((a)):\n        pass\n"
        ),
        ["match x:\n    case P((a)):\n        pass"]
    );
    assert_eq!(
        matches(
            "match x:\n    case P():\n        pass\n",
            "match x:\n    case P(a):\n        pass\n"
        ),
        none()
    );
}

#[test]
fn a_sequence_patterns_own_brackets_take_no_part() {
    // One pattern to CPython however it is bracketed, and whatever comma ends it.
    let source = "match x:\n    case (a, b):\n        pass\n\
                  match x:\n    case a, b:\n        pass\n\
                  match x:\n    case a, b,:\n        pass\n\
                  match x:\n    case (a, b,):\n        pass\n\
                  match x:\n    case [a, b]:\n        pass\n\
                  match x:\n    case [a, b,]:\n        pass\n";
    let all: Vec<String> = source
        .split_inclusive("pass\n")
        .map(|clause| clause.trim_end().to_owned())
        .collect();
    for pattern in ["case a, b:", "case (a, b):", "case [a, b]:"] {
        assert_eq!(
            matches(&format!("match $v:\n    {pattern}\n        pass\n"), source),
            all,
            "{pattern}"
        );
    }
    // A one-element sequence is still a sequence without its comma, so `[a]`, `(a,)` and `a,`
    // are one pattern, and `(a)` is not one of them.
    let one = "match x:\n    case (a,):\n        pass\n\
               match x:\n    case a,:\n        pass\n\
               match x:\n    case [a]:\n        pass\n\
               match x:\n    case [a,]:\n        pass\n\
               match x:\n    case (a):\n        pass\n";
    let sequences = [
        "match x:\n    case (a,):\n        pass",
        "match x:\n    case a,:\n        pass",
        "match x:\n    case [a]:\n        pass",
        "match x:\n    case [a,]:\n        pass",
    ];
    for pattern in ["case a,:", "case [a]:"] {
        assert_eq!(
            matches(&format!("match $v:\n    {pattern}\n        pass\n"), one),
            sequences,
            "{pattern}"
        );
    }
    // Each element's own brackets, not the sequence's: `(a), (b)` and `[a], [b]` are open.
    assert_eq!(
        matches(
            "match $v:\n    case a, b:\n        pass\n",
            "match x:\n    case (a), (b):\n        pass\n"
        ),
        ["match x:\n    case (a), (b):\n        pass"]
    );
    assert_eq!(
        matches(
            "match $v:\n    case [a], [b]:\n        pass\n",
            "match x:\n    case [a, b]:\n        pass\n"
        ),
        none()
    );
    // An empty sequence's brackets are all there is of it, and either kind is the same.
    let empty = "match x:\n    case ():\n        pass\n\
                 match x:\n    case []:\n        pass\n\
                 match x:\n    case [a]:\n        pass\n";
    for pattern in ["case ():", "case []:"] {
        assert_eq!(
            matches(&format!("match $v:\n    {pattern}\n        pass\n"), empty),
            [
                "match x:\n    case ():\n        pass",
                "match x:\n    case []:\n        pass"
            ],
            "{pattern}"
        );
    }
    // A name used twice compares the sequences, not their spelling.
    assert_eq!(
        matches(
            "match $v:\n    case $p:\n        pass\n    case $p:\n        pass\n",
            "match x:\n    case [a]:\n        pass\n    case (a,):\n        pass\n"
        ),
        ["match x:\n    case [a]:\n        pass\n    case (a,):\n        pass"]
    );
}

#[test]
fn a_string_matches_by_its_content_not_its_quotes_or_prefix() {
    let source = "f(\"x\")\nf('x')\nf(r\"x\")\nf('''x''')\nf(\"y\")\n";
    assert_eq!(
        matches("f(\"x\")", source),
        ["f(\"x\")", "f('x')", "f(r\"x\")", "f('''x''')"]
    );
    // Escapes are compared as written, and implicitly concatenated parts joined.
    assert_eq!(
        matches("f(\"a\\nb\")", "f('a\\nb')\nf('a\\tb')\n"),
        ["f('a\\nb')"]
    );
    assert_eq!(matches("f(\"ab\")", "f(\"a\" 'b')\n"), ["f(\"a\" 'b')"]);
    // A bytes literal is not a string.
    assert_eq!(matches("f(\"x\")", "f(b\"x\")\n"), none());
    // A plain part of an f-string's concatenation matches by its content too.
    assert_eq!(
        matches("f(\"a\" f\"{$x}\")", "f('a' f\"{y}\")\n"),
        ["f('a' f\"{y}\")"]
    );
    // An f-string's quotes and prefix take no part either; its literal text does.
    assert_eq!(matches("f\"a{$x}\"", "f'a{y}'\nf\"b{y}\"\n"), ["f'a{y}'"]);
}

#[test]
fn a_hole_inside_a_string_or_a_comment_is_literal_text() {
    assert_eq!(matches("f(\"$x\")", "f(\"$x\")\nf(\"a\")\n"), ["f(\"$x\")"]);
    assert_eq!(
        matches("f(\"cost $x\")", "f('cost $x')\nf('cost 5')\n"),
        ["f('cost $x')"]
    );
    // In an f-string's field it is a hole.
    assert_eq!(
        matches("f\"value is {$x}\"", "f\"value is {a + 1}\"\n"),
        ["f\"value is {a + 1}\""]
    );
    // In an f-string's literal text it is text.
    assert_eq!(matches("f\"$x\"", "f\"$x\"\nf\"y\"\n"), ["f\"$x\""]);
}

#[test]
fn each_kind_of_hole_matches_what_it_stands_for() {
    let source = "handle_request(req, resp)\nhandle_request(req)\n";
    assert_eq!(
        matches("handle_request($a, $b)", source),
        ["handle_request(req, resp)"]
    );
    assert_eq!(
        matches("handle_request($_)", source),
        ["handle_request(req)"]
    );
    assert_eq!(
        matches("handle_request($args...)", source),
        ["handle_request(req, resp)", "handle_request(req)"]
    );
    assert_eq!(
        matches("handle_request($...)", source),
        ["handle_request(req, resp)", "handle_request(req)"]
    );
    // A hole never matches nothing.
    assert_eq!(matches("g($...)", "g()\n"), none());
    assert_eq!(
        matches("g($first, $rest...)", "g(1)\ng(1, 2, 3)\n"),
        ["g(1, 2, 3)"]
    );
}

#[test]
fn a_name_used_twice_matches_equal_code_both_times() {
    let source = "f(a + b, a  +  b)\nf(a, b)\nf(g(x), g( x ))\n";
    assert_eq!(
        matches("f($x, $x)", source),
        ["f(a + b, a  +  b)", "f(g(x), g( x ))"]
    );
    // Different kinds, different strings, and the same parts in another order are not equal.
    assert_eq!(
        matches("f($x, $x)", "f(a, 1)\nf(\"a\", 'b')\nf(\"a\", 'a')\n"),
        ["f(\"a\", 'a')"]
    );
    assert_eq!(
        matches("f($x, $x)", "f(a[1:], a[:1])\nf(a[:1], a[ : 1])\n"),
        ["f(a[:1], a[ : 1])"]
    );
    // A sequence named twice matches the same run both times.
    assert_eq!(
        matches(
            "f($xs...) + g($xs...)",
            "f(1, 2) + g(1, 2)\nf(1, 2) + g(1, 3)\n"
        ),
        ["f(1, 2) + g(1, 2)"]
    );
    // Only the run it took, not what follows it: here the first binding stops before `, 0`.
    assert_eq!(
        matches(
            "f($xs..., 0) + g($xs...)",
            "f(1, 0) + g(1)\nf(1, 2, 0) + g(1, 2)\nf(1, 0) + g(1, 0)\n"
        ),
        ["f(1, 0) + g(1)", "f(1, 2, 0) + g(1, 2)"]
    );
    // A name bound inside a statement - here a call's arguments - and used again as statements
    // in the run compares their code: `x` as an argument and as a statement.
    assert_eq!(
        matches(
            "f($a...)\nh()\n$a...\ng()\n",
            "f(x)\nh()\nx\ng()\nf(x)\nh()\ny\ng()\n"
        ),
        ["f(x)\nh()\nx\ng()"]
    );
    // And between statements, where the run is cut from a block: the second statement is
    // reached only once a one-statement try has failed.
    assert_eq!(
        matches(
            "a()\n$body...\nb()\n$body...\nc()\n",
            "a()\nx\ny\nb()\nx\ny\nc()\na()\nx\ny\nb()\nx\nc()\n"
        ),
        ["a()\nx\ny\nb()\nx\ny\nc()"]
    );
}

#[test]
fn a_name_used_twice_tells_apart_trees_whose_tokens_read_alike() {
    let source = "\
same([(a, b)], [a, b])
same((a + b) * c, a + b * c)
same(x[a,], x[a])
same(f((x,)), f(x))
same({(q for q in r)}, {q for q in r})
same([(q for q in r)], [q for q in r])
same([a, b], [a, (b)])
";
    // Only the last holds the same code twice, `(b)`'s parentheses being redundant.
    assert_eq!(matches("same($x, $x)", source), ["same([a, b], [a, (b)])"]);
    // Nor across statements: a tuple of a tuple and a name is not a name and a tuple, though
    // each is still the same tuple written without its parentheses.
    assert_eq!(
        matches(
            "$x = $y\nreturn $y\n",
            "def f():\n    t = (a, b), c\n    return a, (b, c)\n\
             def g():\n    t = (a, b), c\n    return ((a, b), c)\n"
        ),
        ["t = (a, b), c\n    return ((a, b), c)"]
    );
    // A one-element tuple's comma is the tuple, so it stays in its shape too.
    assert_eq!(matches("x[$a,]", "x[a,]\nx[a]\n"), ["x[a,]"]);
}

#[test]
fn a_name_used_twice_matches_the_same_code_whatever_its_role() {
    // An argument and a keyword, a name and an attribute, a parameter and a name.
    assert_eq!(matches("f($k=$k)", "f(a=a)\nf(a=b)\n"), ["f(a=a)"]);
    assert_eq!(
        matches("$x = $o.$x", "name = self.name\nname = self.other\n"),
        ["name = self.name"]
    );
    assert_eq!(
        matches(
            "def $f($p):\n    return $p\n",
            "def g(a):\n    return a\n\ndef h(a):\n    return b\n"
        ),
        ["def g(a):\n    return a"]
    );
}

#[test]
fn a_trailing_comma_or_a_semicolon_takes_no_part() {
    assert_eq!(matches("f($a, $b)", "f(x, y,)\n"), ["f(x, y,)"]);
    assert_eq!(
        matches(
            "handle_request($args...)",
            "handle_request(\n    a,\n    b,\n)\n"
        ),
        ["handle_request(\n    a,\n    b,\n)"]
    );
    assert_eq!(
        matches("def $f($a, $b):\n    pass\n", "def g(a, b,):\n    pass\n").len(),
        1
    );
    assert_eq!(matches("[1, 2]", "[1, 2,]\n"), ["[1, 2,]"]);
    assert_eq!(
        matches("x = 1\ny = 2\n", "x = 1; y = 2\n"),
        ["x = 1; y = 2"]
    );
    assert_eq!(
        matches("return 1", "def f():\n    return 1;\n"),
        ["return 1"]
    );
    // A one-element tuple stays a tuple, and a tuple index stays apart from a name index.
    assert_eq!(matches("($a,)", "(x,)\n(x)\n"), ["(x,)"]);
    assert_eq!(matches("$s[1]", "a[1,]\na[1]\n"), ["a[1]"]);
}

#[test]
fn a_sequence_at_the_edge_of_statements_is_refused_rather_than_taking_the_block() {
    // Nothing would bound it on that side, so it would reach the edge of its block.
    let refused = |pattern: &str| match compile_pattern(pattern) {
        Err(PatternError::UnboundedSequence {
            name,
            offset,
            leading,
        }) => (name, offset, leading),
        other => panic!("{pattern:?}: {other:?}"),
    };
    assert_eq!(refused("$pre...\nx()\n"), (Some("pre".into()), 0, true));
    assert_eq!(
        refused("x = 1\n$rest...\n"),
        (Some("rest".into()), 6, false)
    );
    assert_eq!(refused("x()\n$...\n"), (None, 4, false));
    // At both edges, the leading one is named.
    assert_eq!(refused("$a...\nx()\n$b...\n"), (Some("a".into()), 0, true));
    // Bounded by code on both sides, or by the node it stands in, a sequence is allowed.
    assert!(compile_pattern("w()\n$mid...\nx()\n").is_ok());
    assert!(compile_pattern("def $f():\n    $body...\n").is_ok());
    assert!(compile_pattern("if $c:\n    x()\n    $rest...\n").is_ok());
    assert!(compile_pattern("f($first, $rest...)").is_ok());
}

#[test]
fn a_run_whose_search_would_grow_faster_than_quadratic_is_refused() {
    // Two sequences together: nothing settles how many statements each takes.
    match compile_pattern("w()\n$a...\n$b...\nx()\n") {
        Err(PatternError::SequencesTogether { name, offset, .. }) => {
            assert_eq!((name.as_deref(), offset), (Some("b"), 10));
        }
        other => panic!("{other:?}"),
    }
    // Where the run starts and where `$a` and `$b` stop are three places that decide later
    // code, named at the last of them: the first `$b`.
    match compile_pattern("w()\n$a...\nx()\n$b...\ny()\n$a...\nx()\n$b...\nz()\n") {
        Err(PatternError::ThirdPlace { spelled, offset }) => {
            assert_eq!((spelled.as_str(), offset), ("$b...", 14));
        }
        other => panic!("{other:?}"),
    }
    // One such place is allowed: a sequence named twice, or a name used across statements.
    assert!(compile_pattern("w()\n$a...\nx()\n$a...\ny()\n").is_ok());
    assert!(compile_pattern("f($v)\n$...\ng($v)\n$...\nh($v)\n").is_ok());
    assert!(compile_pattern("w()\n$...\nx()\n$...\ny()\n").is_ok());
    // Inside a node, which starts where it stands, the same two stops are the square; a third
    // makes the cube.
    assert!(compile_pattern("f(w, $a..., x, $b..., y, $a..., x, $b..., z)").is_ok());
    match compile_pattern("f(w, $a..., x, $b..., y, $c..., z, $a..., x, $b..., y, $c...)") {
        Err(PatternError::ThirdPlace { spelled, .. }) => assert_eq!(spelled, "$c..."),
        other => panic!("{other:?}"),
    }
    assert!(
        compile_pattern("def $f():\n    w()\n    $a...\n    x()\n    $a...\n    y()\n").is_ok()
    );
}

#[test]
fn two_sequences_together_in_any_list_are_refused() {
    // Nothing between them says how many items each takes, whether the list is a run of
    // statements, a block's statements, arguments, elements or parameters.
    for (pattern, offset) in [
        ("w()\n$a...\n$b...\nx()\n", 10),
        ("def $f():\n    w()\n    $a...\n    $b...\n    x()\n", 32),
        ("if $c:\n    $a...\n    $b...\n", 21),
        ("f($a..., $b...)", 9),
        ("f($a..., $...)", 9),
        ("[$a..., $b...]", 8),
        ("{$a..., $b...}", 8),
        ("def $f($a..., $b...): pass", 14),
        ("lambda $a..., $b...: 0", 14),
        ("import $a..., $b...", 14),
        ("del $a..., $b...", 11),
        ("@retry($a..., $b...)", 14),
        ("$a... < $b...", 8),
    ] {
        match compile_pattern(pattern) {
            Err(err @ PatternError::SequencesTogether { .. }) => {
                assert_eq!(err.offset(), Some(offset), "{pattern:?}");
            }
            other => panic!("{pattern:?}: {other:?}"),
        }
    }
    // Code between them bounds each, as a `/` or a `*` does among parameters.
    for pattern in [
        "f($a..., x, $b...)",
        "def $f($a..., /, $b...): pass",
        "def $f($a..., *, $b...): pass",
        "def $f($a..., *$r, $b...): pass",
        "w()\n$a...\nx()\n$b...\ny()\n",
    ] {
        assert!(compile_pattern(pattern).is_ok(), "{pattern:?}");
    }
    // One list's last sequence and the next list's first are not together.
    assert!(compile_pattern("f($a...)($b...)").is_ok());
}

#[test]
fn a_sequence_stands_only_as_items_of_a_list() {
    // A place that holds one node is not a list, even where optional syntax follows it there,
    // which a sequence would take too.
    for (pattern, offset) in [
        ("$t = $v...", 5),
        ("t = u = $v...", 8),
        ("$t += $v...", 6),
        ("$x: int = $v...", 10),
        ("$x: $a...", 4),
        ("assert $c...", 7),
        ("raise $e...", 6),
        ("return $v...", 7),
        ("$a[$s...]", 3),
        ("$a[1:$s...]", 5),
        ("($e for $q in $w...)", 14),
        ("f\"{$v...}\"", 3),
        ("f(*$a...)", 3),
        ("f(k=$v...)", 4),
        ("$a... + $b", 0),
        ("@$d...", 1),
        ("def $f(*$a...): pass", 8),
        ("from $m... import x", 5),
    ] {
        match compile_pattern(pattern) {
            Err(err @ PatternError::NotInAList { .. }) => {
                assert_eq!(err.offset(), Some(offset), "{pattern:?}");
            }
            other => panic!("{pattern:?}: {other:?}"),
        }
    }
    // Each list Python has takes one, wherever in the list it stands.
    for pattern in [
        "$t... = 1",
        "$a, $b... = $v",
        "del $a...",
        "import $m...",
        "from m import $n...",
        "global $n...",
        "with $o...: pass",
        "$a and $b...",
        "$a < $b...",
        "[$x for $y in $z if $c...]",
        "f($a, $b...)",
        "f($a..., k=1)",
        "{$a...}",
        "($a, $b...)",
        "$a[$i, $j...]",
        "def $f($p...): pass",
        "def $f($a, /, $p...): pass",
        "def $f(*, $k...): pass",
        "def $f[$t...](): pass",
        "class $c($b...): pass",
        "lambda $p...: 0",
        "@retry($a...)",
        "match $s:\n    case [$p...]:\n        pass\n    case $c($q...):\n        pass\n    case 1 | $r...:\n        pass\n",
        "w()\n$body...\nx()\n",
    ] {
        assert!(compile_pattern(pattern).is_ok(), "{pattern:?}");
    }
}

#[test]
fn a_sequence_among_a_comparison_s_operands_takes_the_operators_between_them() {
    let source = "a = x < y
b = x < y == z
c = x == y < z
d = x + y + z
";
    // The pattern's own operator is compared; those between the operands a sequence takes are
    // the sequence's.
    assert_eq!(matches("$a < $b...", source), ["x < y", "x < y == z"]);
    assert_eq!(matches("$a... < $b", source), ["x < y", "x == y < z"]);
    // A sum nests, so its operands are no list.
    assert!(matches!(
        compile_pattern("$a + $b..."),
        Err(PatternError::NotInAList { .. })
    ));
}

#[test]
fn a_sequence_takes_a_slash_or_a_bare_star_at_its_edge() {
    let source = "def h1(a, /, b): pass
def h2(a, /): pass
def h3(*, b): pass
def h4(*, b, **kw): pass
def h5(a, *, b): pass
";
    // Between its items a sequence always took them; at its edge it takes them too, so a
    // pattern need not spell what divides the parameters to reach them.
    assert_eq!(
        matches("def $f($p...): $...", source),
        [
            "def h1(a, /, b): pass",
            "def h2(a, /): pass",
            "def h3(*, b): pass",
            "def h4(*, b, **kw): pass",
            "def h5(a, *, b): pass"
        ]
    );
    assert_eq!(
        matches("def $f($p..., b): $...", source),
        ["def h1(a, /, b): pass", "def h5(a, *, b): pass"]
    );
    assert_eq!(
        matches(
            "lambda $p...: $b",
            "f = lambda a, /: a
g = lambda *, k: k
"
        ),
        ["lambda a, /: a", "lambda *, k: k"]
    );
    // A sequence still takes at least one item, so a divider alone is not enough.
    assert_eq!(
        matches("def $f(a, $p...): $...", source),
        ["def h1(a, /, b): pass", "def h5(a, *, b): pass"]
    );
    // A hole for one node is one parameter, and takes no divider.
    assert_eq!(matches("def $f($p): $...", source), none());
    // What a sequence takes includes the divider, so writing it back keeps it.
    let pattern = compile_pattern("def $f($p...): $...").unwrap();
    let arena = parse_module(source).unwrap();
    let captured: Vec<&str> = find_captured(&pattern, &arena, &["p"])
        .into_iter()
        .map(|m| &source[m.captures[0].clone()])
        .collect();
    assert_eq!(
        captured,
        ["a, /, b", "a, /", "*, b", "*, b, **kw", "a, *, b"]
    );
}

#[test]
fn a_hole_among_a_lambda_s_parameters_is_one_parameter() {
    let source = "f = lambda q, r=1: q
g = lambda q: q
h = lambda: 0
";
    assert_eq!(matches("lambda $p: $b", source), ["lambda q: q"]);
    assert_eq!(
        matches("lambda $p...: $b", source),
        ["lambda q, r=1: q", "lambda q: q"]
    );
    assert_eq!(matches("lambda $p, $q: $b", source), ["lambda q, r=1: q"]);
    assert_eq!(matches("lambda: $b", source), ["lambda: 0"]);
}

#[test]
fn a_sequence_between_statements_takes_as_few_as_it_can() {
    let source = "open_db()\na = 1\nclose_db()\nb = 2\nopen_db()\nc = 3\nclose_db()\n";
    // One match per pair, never one from the first open to the last close.
    assert_eq!(
        matches("open_db()\n$body...\nclose_db()\n", source),
        [
            "open_db()\na = 1\nclose_db()",
            "open_db()\nc = 3\nclose_db()"
        ]
    );
    // From each place it can start, as far as the pattern needs, and at least one statement.
    let source = "w()\nw()\nx()\nx()\n";
    assert_eq!(
        matches("w()\n$mid...\nx()\n", source),
        ["w()\nw()\nx()", "w()\nx()\nx()"]
    );
    assert_eq!(matches("w()\n$mid...\nw()\n", source), none());
}

#[test]
fn a_match_inside_a_match_is_its_own_match() {
    assert_eq!(matches("f($x)", "f(f(1))\n"), ["f(f(1))", "f(1)"]);
}

#[test]
fn statements_in_a_row_match_where_they_stand_together_in_one_block() {
    let source = "def g():\n    x = 1\n    y = 2\n    z = 3\n\nx = 1\nq = 0\ny = 2\n";
    assert_eq!(matches("x = 1\ny = 2\n", source), ["x = 1\n    y = 2"]);
    assert_eq!(
        matches("def $f():\n    $body...\n", source),
        ["def g():\n    x = 1\n    y = 2\n    z = 3"]
    );
    assert_eq!(
        matches(
            "def $f($args...):\n    return $v\n",
            "def h(a, b):\n    return a\n"
        ),
        ["def h(a, b):\n    return a"]
    );
}

#[test]
fn a_run_of_statements_or_a_sequence_stays_in_one_block() {
    // Within a function's body, but never out of it.
    assert_eq!(
        matches(
            "y = 1\n$mid...\nreturn $x\n",
            "def f(a):\n    y = 1\n    g()\n    return a\n"
        ),
        ["y = 1\n    g()\n    return a"]
    );
    assert_eq!(
        matches(
            "w()\n$mid...\nx()\n",
            "if c:\n    w()\nelse:\n    v()\n    x()\n"
        ),
        none()
    );
    // Not from a branch into its else clause.
    assert_eq!(
        matches("if $c:\n    $body...\n", "if a:\n    x()\nelse:\n    y()\n"),
        none()
    );
    assert_eq!(
        matches(
            "x = 1\n$rest...\nz()\n",
            "if c:\n    x = 1\nelse:\n    y()\n    z()\n"
        ),
        none()
    );
    // Not across a for's else, nor from a try's body over its handlers.
    assert_eq!(
        matches(
            "for $x in $y:\n    $body...\n",
            "for i in j:\n    p()\nelse:\n    q()\n"
        ),
        none()
    );
    assert_eq!(
        matches(
            "try:\n    $body...\nfinally:\n    $f...\n",
            "try:\n    a()\nexcept E:\n    b()\nfinally:\n    c()\n"
        ),
        none()
    );
    // Within its own block it still takes every statement.
    assert_eq!(
        matches(
            "for $x in $y:\n    $body...\n",
            "for i in j:\n    p()\n    q()\n"
        ),
        ["for i in j:\n    p()\n    q()"]
    );
}

#[test]
fn a_statement_pattern_matches_a_statement_of_that_shape() {
    assert_eq!(
        matches(
            "return $x",
            "def f():\n    return 1\n\ndef g():\n    return\n"
        ),
        ["return 1"]
    );
    assert_eq!(matches("$x = 0", "a = 0\nb = 1\n"), ["a = 0"]);
}

/// Whether `a` as a pattern matches the whole of `b`, and the other way round.
fn alike(a: &str, b: &str) -> (bool, bool) {
    let whole = |pattern: &str, source: &str| matches(pattern, source).iter().any(|m| m == source);
    (whole(a, b), whole(b, a))
}

#[test]
fn parentheses_and_commas_cpythons_tree_does_not_record_take_no_part() {
    // Each pair is one tree to CPython, so each matches the other.
    for (a, b) in [
        ("from x import (a, b)", "from x import a, b"),
        ("from x import (a, b,)", "from x import a, b"),
        (
            "with (open(p), open(q)):\n    pass",
            "with open(p), open(q):\n    pass",
        ),
        (
            "with (open(p), open(q),):\n    pass",
            "with open(p), open(q):\n    pass",
        ),
        // The statement's pair, not the one around `b`, which only wraps it.
        ("with (a, (b)):\n    pass", "with a, b:\n    pass"),
        ("class A():\n    pass", "class A:\n    pass"),
        ("x = (a, b,)", "x = a, b"),
        ("x = a, b,", "x = a, b"),
    ] {
        assert_eq!(alike(a, b), (true, true), "{a:?} and {b:?}");
    }
    // And each of these is two trees to CPython, so neither matches the other.
    for (a, b) in [
        ("with (a, b) as c:\n    pass", "with a, b as c:\n    pass"),
        ("class A(B):\n    pass", "class A:\n    pass"),
        ("x = (a,)", "x = a"),
    ] {
        assert_eq!(alike(a, b), (false, false), "{a:?} and {b:?}");
    }
}

#[test]
fn the_spacing_a_self_documenting_field_prints_takes_part() {
    // `f"{v = }"` prints `v = 1` where `f"{v=}"` prints `v=1`, and CPython's trees differ.
    for (a, b) in [
        ("print(f\"{v=}\")", "print(f\"{v = }\")"),
        ("print(f\"{ v=}\")", "print(f\"{v=}\")"),
        ("print(f\"{v=!r}\")", "print(f\"{v = !r}\")"),
    ] {
        assert_eq!(alike(a, b), (false, false), "{a:?} and {b:?}");
    }
    // Spacing in a field that does not print itself is still layout.
    assert_eq!(alike("print(f\"{v}\")", "print(f\"{ v }\")"), (true, true));
    assert_eq!(
        matches("print(f\"{$x = }\")", "print(f\"{v = }\")\n"),
        ["print(f\"{v = }\")"]
    );
}

#[test]
fn implicitly_concatenated_f_strings_are_not_joined() {
    // One tree to CPython, but quaff keeps an f-string's parts apart, as decided for the MVP.
    let source = "f\"{a}\" f\"{b}\"\n";
    assert_eq!(matches("f\"{$x}{$y}\"", source), none());
    assert_eq!(
        matches("f\"{$x}\" f\"{$y}\"", source),
        ["f\"{a}\" f\"{b}\""]
    );
}

#[test]
fn a_hole_inside_a_dotted_name_is_refused_saying_why() {
    for (pattern, offset) in [("import a.$m", 9), ("from a.$m import x", 7)] {
        match compile_pattern(pattern) {
            Err(err @ PatternError::InsideAName { .. }) => {
                assert_eq!(err.offset(), Some(offset), "{pattern}");
                assert!(
                    err.to_string()
                        .contains("stands inside a name Python reads as one")
                );
            }
            other => panic!("{pattern}: {other:?}"),
        }
    }
    // A hole for the whole name, or in a string or comment, is not inside a name.
    assert!(compile_pattern("import $m").is_ok());
    assert!(compile_pattern("from $m import x").is_ok());
    assert!(compile_pattern("f(\"a.$m\")  # a.$m").is_ok());
}

#[test]
fn an_indented_pattern_is_refused_as_python_refuses_an_indented_file() {
    match compile_pattern("    f($x)") {
        Err(err @ PatternError::Invalid { .. }) => {
            assert_eq!(err.offset(), Some(0));
            assert!(err.to_string().contains("Unexpected indentation"), "{err}");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_name_used_twice_tells_a_string_from_bytes_with_the_same_content() {
    // Different values to Python, so different code, though their content reads alike.
    let source = "same(\"ab\", b\"ab\")\nsame(\"ab\", 'ab')\nsame(b\"ab\", b'ab')\n";
    assert_eq!(
        matches("same($x, $x)", source),
        ["same(\"ab\", 'ab')", "same(b\"ab\", b'ab')"]
    );
}

#[test]
fn hole_spellings_in_a_string_or_comment_are_literal_text_whatever_they_are() {
    // `$_...` and a name used both ways are refused only where they are holes.
    let source = "log(\"$_...\")\nf(y)  # see $x...\n";
    assert_eq!(matches("log(\"$_...\")", source), ["log(\"$_...\")"]);
    assert_eq!(matches("f($x)  # see $x...", source), ["f(y)"]);
    assert!(matches!(
        compile_pattern("f($_...)"),
        Err(PatternError::UnboundNamedSequence { offset: 2, .. })
    ));
    assert!(matches!(
        compile_pattern("f($x, $x...)"),
        Err(PatternError::MixedHole { offset: 6, .. })
    ));
}

#[test]
fn a_node_is_asked_again_when_a_name_it_bound_fails_later() {
    // `f`'s `$a` must take `1, 0, 2` for `g` to hold the same, though `1` alone lets `f` match.
    let source = "f(1, 0, 2, 0, 3) + g(1, 0, 2)\nf(1, 0, 2, 0, 3) + g(1, 0, 2, 0, 3, 4)\n";
    assert_eq!(
        matches("f($a..., 0, $b...) + g($a...)", source),
        ["f(1, 0, 2, 0, 3) + g(1, 0, 2)"]
    );
    // One stop divides `f`'s arguments between `$a` and `$b`, and `$b` ends where they do, so
    // the node's ways are one choice, however many names they move.
    assert_eq!(
        matches(
            "f($a..., 0, $b...) + g($a..., x, $b...)",
            "f(1, 0, 2) + g(1, x, 2)\nf(1, 0, 2) + g(1, 2, x)\n"
        ),
        ["f(1, 0, 2) + g(1, x, 2)"]
    );
    // Three stops in it are as many ways as their triples, each compared with `g`'s
    // arguments: refused, where two are the square.
    assert!(compile_pattern("f($a..., 0, $b..., 0, $c...) + g($a..., x, $b...)").is_ok());
    assert!(matches!(
        compile_pattern("f($a..., 0, $b..., 0, $c..., 0, $d...) + g($a..., 0, $b..., 0, $c...)"),
        Err(PatternError::ThirdPlace { .. })
    ));
}

#[test]
fn a_stop_in_a_nodes_own_list_still_counts_when_its_name_is_used_outside() {
    // `$c...` and its repeat end where `f`'s arguments do, so their length is settled and
    // `$a`'s and `$b`'s stops are the only two, the square, whether or not `$b` is used after.
    for pattern in [
        "f($a..., 1, $b..., 2, $b..., 3, $c..., 4, $c...)",
        "f($a..., 1, $b..., 2, $b..., 3, $c..., 4, $c...) + g($b...)",
    ] {
        assert!(compile_pattern(pattern).is_ok(), "{pattern}");
    }
    // With a sequence after them, `$c...` stops anywhere too: three stops, the cube.
    for pattern in [
        "f($a..., 1, $b..., 2, $b..., 3, $c..., 4, $c..., 5, $d...)",
        "f($a..., 1, $b..., 2, $b..., 3, $c..., 4, $c..., 5, $d...) + g($b...)",
    ] {
        assert!(
            matches!(
                compile_pattern(pattern),
                Err(PatternError::ThirdPlace { .. })
            ),
            "{pattern}"
        );
    }
}

#[test]
fn a_string_after_a_sequence_stands_only_where_its_content_does() {
    let source = "f(1, \"x\")\nf(1, \"y\")\n";
    assert_eq!(matches("f($..., \"x\")", source), ["f(1, \"x\")"]);
}

#[test]
fn a_decorator_alone_matches_any_decorator_of_its_shape() {
    let source = "@cache\n@retry(3)  # why\ndef f():\n    pass\n\nclass A:\n    @retry(n=1)\n    def g(self):\n        pass\n";
    assert_eq!(matches("@cache", source), ["@cache"]);
    assert_eq!(matches("@retry($n)", source), ["@retry(3)", "@retry(n=1)"]);
    assert_eq!(matches("@$d", source).len(), 3);
    // Not the decorated definition's other parts, nor a call that is not a decorator.
    assert_eq!(matches("@f", source), none());
    assert_eq!(matches("@cache", "cache\n"), none());
}

#[test]
fn several_decorators_alone_are_refused_and_an_error_is_the_patterns_own() {
    assert_eq!(
        compile_pattern("@a\n@b").unwrap_err(),
        PatternError::SeveralDecorators
    );
    // A pattern that is not Python however it is read reports its own error, not one about
    // the definition added after a decorator.
    let err = compile_pattern("@").unwrap_err();
    assert!(matches!(err, PatternError::Invalid { .. }), "{err:?}");
    assert_eq!(err.offset(), Some(1));
    let err = compile_pattern("@a\nx = 1").unwrap_err();
    assert!(matches!(err, PatternError::Invalid { .. }), "{err:?}");
}

#[test]
fn a_keyword_argument_with_its_name_written_is_found_wherever_it_stands() {
    let source =
        "run(cmd, timeout=5)\nrun(cmd, check=True, timeout=5, text=True)\nrun(timeout=5)\n";
    let all = [
        "run(cmd, timeout=5)",
        "run(cmd, check=True, timeout=5, text=True)",
    ];
    assert_eq!(matches("run($..., timeout=$t)", source), all);
    // Where it is written says nothing, so the sequence may be written on either side.
    assert_eq!(matches("run(timeout=$t, $...)", source), all);
    // A sequence still takes one argument or more.
    assert_eq!(matches("run(timeout=$t)", source), ["run(timeout=5)"]);
    // Two keyword arguments match in either order, and every argument is still spelt.
    assert_eq!(
        matches(
            "f(a=$x, b=$y)",
            "f(b=2, a=1)\nf(a=1, b=2)\nf(a=1, b=2, c=3)\n"
        ),
        ["f(b=2, a=1)", "f(a=1, b=2)"]
    );
    // The positional arguments and the rest keep their order.
    assert_eq!(
        matches(
            "f(x, y, k=$v)",
            "f(k=1, *[x, y])\nf(x, y, k=1)\nf(y, x, k=1)\n"
        ),
        ["f(x, y, k=1)"]
    );
}

#[test]
fn a_keyword_argument_whose_name_is_a_hole_or_that_unpacks_keeps_its_place() {
    assert_eq!(
        matches("f($k=1, $...)", "f(a=1, b=2)\nf(b=2, a=1)\n"),
        ["f(a=1, b=2)"]
    );
    assert_eq!(
        matches("f(**$m, a=$v)", "f(**kw, a=1)\nf(a=1, **kw)\n"),
        ["f(**kw, a=1)", "f(a=1, **kw)"]
    );
}

#[test]
fn a_hole_may_follow_a_keyword_argument_in_a_pattern() {
    // Python refuses a positional argument there, but a hole stands for arguments of any kind.
    assert_eq!(
        matches(
            "f(a=1, $x, $y)",
            "f(a=1, b=2, c=3)\nf(x, **kw, a=1)\nf(a=1, b=2)\n"
        ),
        ["f(a=1, b=2, c=3)", "f(x, **kw, a=1)"]
    );
}

#[test]
fn sequences_divided_only_by_a_found_keyword_stand_together() {
    match compile_pattern("run($a..., timeout=$t, $b...)") {
        Err(
            err @ PatternError::SequencesTogether {
                across_key: true, ..
            },
        ) => {
            assert_eq!(err.offset(), Some(23));
            assert!(err.to_string().contains("divides nothing"), "{err}");
        }
        other => panic!("{other:?}"),
    }
    // A keyword whose name is a hole keeps its place, and so divides them.
    assert!(compile_pattern("run($a..., $k=$t, $b...)").is_ok());
}

#[test]
fn a_name_shared_with_a_found_keyword_holding_a_sequence_before_it_is_refused() {
    match compile_pattern("g([$a...], k=[$a...])") {
        Err(err @ PatternError::SharedWithKey { .. }) => {
            assert_eq!(err.offset(), Some(3));
            assert!(
                err.to_string().starts_with("\"$a...\" is also used"),
                "{err}"
            );
        }
        other => panic!("{other:?}"),
    }
    assert!(compile_pattern("g(k=[$a...], m=[$a...])").is_ok());
    assert!(compile_pattern("g($a, k=$a)").is_ok());
}

#[test]
fn a_plain_argument_after_a_keyword_argument_is_still_not_python() {
    // Only a hole there is starred: written code is Python's to refuse.
    match compile_pattern("f(a=1, x)") {
        Err(err @ PatternError::Invalid { .. }) => {
            assert!(
                err.to_string()
                    .contains("Positional argument cannot follow keyword argument"),
                "{err}"
            );
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_name_used_twice_ignores_keyword_order_inside_a_node_but_a_sequence_does_not() {
    let source = "g(f(a=1, b=2), f(b=2, a=1))\ng(f(a=1, b=2), f(b=2, a=2))\n";
    assert_eq!(
        matches("g($x, $x)", source),
        ["g(f(a=1, b=2), f(b=2, a=1))"]
    );
    // A sequence's own items are compared in the order written, a recorded exception.
    assert_eq!(
        matches(
            "f($s...) + g($s...)",
            "f(a=1, b=2) + g(b=2, a=1)\nf(a=1, b=2) + g(a=1, b=2)\n"
        ),
        ["f(a=1, b=2) + g(a=1, b=2)"]
    );
}

#[test]
fn a_repeated_keyword_may_be_met_by_any_of_its_arguments() {
    // Python refuses to run such a call, but its code holds what the pattern spells.
    assert_eq!(matches("f(a=2, $x)", "f(a=1, a=2)\n"), ["f(a=1, a=2)"]);
    assert_eq!(matches("f(a=2)", "f(a=1, a=2)\n"), none());
}

#[test]
fn a_dicts_entries_are_a_list_a_sequence_stands_in_and_keep_their_order() {
    let source =
        "d = {\"k\": 1, \"j\": 2}\nd = {\"j\": 2, \"k\": 1, \"m\": 3}\nd = {**base, \"k\": (1)}\n";
    assert_eq!(
        matches("{\"k\": $v, $...}", source),
        ["{\"k\": 1, \"j\": 2}"]
    );
    assert_eq!(
        matches("{$..., \"k\": $v, $...}", source),
        ["{\"j\": 2, \"k\": 1, \"m\": 3}"]
    );
    // An unpacked mapping is an entry too, and a hole may stand for it.
    assert_eq!(
        matches("{$..., \"k\": $v}", source),
        ["{**base, \"k\": (1)}"]
    );
    assert_eq!(matches("{**$m, $...}", source), ["{**base, \"k\": (1)}"]);
    // One hole is one entry, as one hole among arguments is one argument; alone in braces it is
    // a set's element, as Python reads `{x}`.
    assert_eq!(matches("{$e, \"k\": $v}", source), ["{**base, \"k\": (1)}"]);
    assert_eq!(matches("{$e}", "d = {\"a\": 1}\nd = {a}\n"), ["{a}"]);
    // A dict's order is the language's, so its entries are not found by their keys.
    assert_eq!(
        matches("{\"k\": $v, \"j\": $w}", source),
        ["{\"k\": 1, \"j\": 2}"]
    );
}

#[test]
fn two_sequences_together_among_a_dicts_entries_are_refused() {
    match compile_pattern("{$a..., $b...}") {
        Err(
            err @ PatternError::SequencesTogether {
                across_key: false, ..
            },
        ) => {
            assert_eq!(err.offset(), Some(8));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_mistyped_pattern_keeps_the_error_its_text_earns() {
    // A star that only makes the text Python some other way, `f(x **b)`, is not kept.
    for (pattern, message) in [
        ("f(x $b)", "Expected `,`, found identifier"),
        ("[$a $b]", "Expected `,`, found identifier"),
        (
            "f(k=1, $b.x)",
            "Positional argument cannot follow keyword argument",
        ),
    ] {
        match compile_pattern(pattern) {
            Err(err @ PatternError::Invalid { .. }) => {
                assert!(err.to_string().ends_with(message), "{pattern}: {err}");
            }
            other => panic!("{pattern}: {other:?}"),
        }
    }
    // After `**`, a hole stands for one of the keyword arguments Python allows there.
    assert_eq!(
        matches("f(**$m, $a)", "f(**kw, a=1)\nf(**kw)\n"),
        ["f(**kw, a=1)"]
    );
}

#[test]
fn a_repeated_keyword_inside_a_node_is_met_whichever_way_a_later_item_needs() {
    assert_eq!(
        matches("f(g(m=$a, $_), $a)", "f(g(m=2, m=1), 1)\n"),
        ["f(g(m=2, m=1), 1)"]
    );
    assert_eq!(
        matches("f(k=g(m=$a, $_), h=$a)", "f(h=1, k=g(m=2, m=1))\n"),
        ["f(h=1, k=g(m=2, m=1))"]
    );
}

#[test]
fn a_hole_that_may_be_empty_matches_with_and_without_what_it_stands_for() {
    let source = "f()
f(1)
f(1, 2)
def d0(): pass
def d1(a): pass
def d2(a, /): pass
def d3(*, b): pass
class C0: pass
class C1(): pass
class C2(B): pass
@d
def g0(): pass
@d()
def g1(): pass
@d(1)
def g2(): pass
";
    let calls = |pattern: &str| -> Vec<String> {
        matches(pattern, source)
            .into_iter()
            .filter(|m| m.starts_with('f'))
            .collect()
    };
    assert_eq!(calls("f($~a...)"), ["f()", "f(1)", "f(1, 2)"]);
    assert_eq!(calls("f($~...)"), ["f()", "f(1)", "f(1, 2)"]);
    // Without `~` a sequence takes one or more, as it always has.
    assert_eq!(calls("f($a...)"), ["f(1)", "f(1, 2)"]);
    // The separator beside it goes with it.
    assert_eq!(calls("f(1, $~a...)"), ["f(1)", "f(1, 2)"]);
    assert_eq!(calls("f($~a..., 2)"), ["f(1, 2)"]);
    // Zero or one node.
    assert_eq!(calls("f($~x)"), ["f()", "f(1)"]);
    assert_eq!(calls("f($~_)"), ["f()", "f(1)"]);
    assert_eq!(calls("f($~x, $~y)"), ["f()", "f(1)", "f(1, 2)"]);
    // Two side by side, both left out, each with a separator of its own.
    assert_eq!(
        matches("g($~a, $~b, \"c\")", "g(\"c\")\ng(1, \"c\")\n"),
        ["g(\"c\")", "g(1, \"c\")"]
    );
    assert_eq!(
        matches("def $f($~p...): $...", source),
        [
            "def d0(): pass",
            "def d1(a): pass",
            "def d2(a, /): pass",
            "def d3(*, b): pass"
        ]
    );
    // Python leaves a class's empty brackets out, so the pattern's go where its holes are empty.
    assert_eq!(
        matches("class $c($~b...): $...", source),
        ["class C0: pass", "class C1(): pass", "class C2(B): pass"]
    );
    // A decorator that is a name is no call: `@d($~...)` is the call with or without arguments.
    let decorators: Vec<String> = matches("@d($~...)", source);
    assert_eq!(decorators, ["@d()", "@d(1)"]);
    assert_eq!(matches("@d", source), ["@d"]);
    assert_eq!(
        matches("lambda $~p...: $b", "f = lambda: 0\ng = lambda q: q\n"),
        ["lambda: 0", "lambda q: q"]
    );
    assert_eq!(
        matches("return $~v", "def f():\n    return\n    return 1\n"),
        ["return", "return 1"]
    );
    // Between statements, as anywhere else.  It takes something where it can, as `$mid...`
    // would: from the first `w()` that is as far as the last `x()`, so it is nothing only where
    // nothing stands between.
    assert_eq!(
        matches("w()\n$~mid...\nx()\n", "w()\nx()\nw()\ny()\nx()\n"),
        ["w()\nx()\nw()\ny()\nx()", "w()\ny()\nx()"]
    );
    assert_eq!(matches("w()\n$~mid...\nx()\n", "w()\nx()\n"), ["w()\nx()"]);
}

#[test]
fn a_hole_that_may_be_empty_takes_something_where_it_can() {
    let captured = |pattern: &str, source: &str, names: &[&str]| -> Vec<Vec<String>> {
        let pattern = compile_pattern(pattern).unwrap();
        let arena = parse_module(source).unwrap();
        find_captured(&pattern, &arena, names)
            .into_iter()
            .map(|m| {
                m.captures
                    .into_iter()
                    .map(|range| source[range].to_owned())
                    .collect()
            })
            .collect()
    };
    // Left to right, each takes something where the rest still matches, and nothing only where
    // it must: so `$~x...` binds what `$x...` would, wherever `$x...` matches.
    assert_eq!(captured("f($~x, $~y)", "f(1)\n", &["x", "y"]), [["1", ""]]);
    assert_eq!(
        captured("[$~a..., 1, $~b...]", "[1, 1]\n", &["a", "b"]),
        [["1", ""]]
    );
    assert_eq!(
        captured("f($~a...)", "f()\nf(1, 2)\n", &["a"]),
        [[""], ["1, 2"]]
    );
    // A name used twice that matched nothing matches nothing again.
    assert_eq!(
        matches(
            "f($~a...) + g($~a...)",
            "f() + g()\nf() + g(1)\nf(1) + g(1)\n"
        ),
        ["f() + g()", "f(1) + g(1)"]
    );
}

#[test]
fn a_hole_that_may_be_empty_is_refused_where_the_code_cannot_do_without_it() {
    for (pattern, offset) in [
        ("$t = $~v", 5),
        ("$a + $~b", 5),
        ("$x[$~i]", 3),
        ("raise $e from $~c", 14),
    ] {
        match compile_pattern(pattern) {
            Err(err @ PatternError::CannotBeLeftOut { .. }) => {
                assert_eq!(err.offset(), Some(offset), "{pattern:?}");
                assert!(
                    err.to_string()
                        .contains("may be empty, but the code cannot leave out"),
                    "{err}"
                );
            }
            other => panic!("{pattern:?}: {other:?}"),
        }
    }
    // The language decides: a slice's upper bound may be left out, a call's arguments too.
    for pattern in ["$x[$a:$~b]", "print($~a...)", "return $~v", "yield $~v"] {
        assert!(compile_pattern(pattern).is_ok(), "{pattern:?}");
    }
    // At the edge of a run of statements, every match would be found again without it.
    for (pattern, offset) in [("$~x\nf()\n", 0), ("f()\n$~x\n", 4)] {
        assert!(
            matches!(compile_pattern(pattern), Err(PatternError::EmptyAtEdge { offset: at, .. }) if at == offset),
            "{pattern:?}"
        );
    }
    assert!(matches!(
        compile_pattern("f()\n$~x...\n"),
        Err(PatternError::UnboundedSequence { .. })
    ));
    // What may be empty divides nothing, so the sequences on either side stand together.
    match compile_pattern("f($a..., $~x, $b...)") {
        Err(
            err @ PatternError::SequencesTogether {
                across_empty: true, ..
            },
        ) => {
            assert_eq!(err.offset(), Some(14));
            assert!(
                err.to_string()
                    .starts_with("\"$b...\" stands with another sequence"),
                "{err}"
            );
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        compile_pattern("f($~_...)"),
        Err(PatternError::UnboundNamedSequence {
            may_be_empty: true,
            ..
        })
    ));
}

#[test]
fn a_hole_that_may_be_empty_leaves_what_divides_or_joins_its_neighbours_in_place() {
    // A comparison's operators join its operands, and leaving one out with either operator
    // beside it would change which joins what is left, so it may be left out only between two
    // alike.
    assert!(matches!(
        compile_pattern("a < $~b == c"),
        Err(PatternError::CannotBeLeftOut { offset: 4, .. })
    ));
    assert_eq!(
        matches("a < $~b < c", "a < c\na == c\na < b < c\n"),
        ["a < c", "a < b < c"]
    );
    // A divider is no separator: it stays where the item goes, and a sequence that may be empty
    // takes one alone.
    let source = "def g(a, /, b): pass\ndef h(a, /): pass\ndef i(a): pass\ndef j(*, a): pass\n";
    assert_eq!(
        matches("def $f(a, /, $~b): $...", source),
        ["def g(a, /, b): pass", "def h(a, /): pass"]
    );
    assert_eq!(
        matches("def $f($~p..., a): $...", source),
        ["def i(a): pass", "def j(*, a): pass"]
    );
}
