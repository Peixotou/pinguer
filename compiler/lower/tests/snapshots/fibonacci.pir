program "fibonacci.pgr", main f2

func f0 fibRecursive(_0: i64) -> i64 {
    _1: bool
    _2: bool
    _3: i64
    _4: i64
    _5: bool
    _6: i64
    _7: i64
    _8: bool
    _9: i64
bb0:
    _1 = lt _0, 2_i64
    branch _1, bb1, bb2
bb1:
    return _0
bb2:
    _2 = overflows sub _0, 1_i64
    branch _2, bb3, bb4
bb3:
    trap integer overflow at 10:27
bb4:
    _3 = sub _0, 1_i64
    _4 = call f0(_3)
    _5 = overflows sub _0, 2_i64
    branch _5, bb5, bb6
bb5:
    trap integer overflow at 10:49
bb6:
    _6 = sub _0, 2_i64
    _7 = call f0(_6)
    _8 = overflows add _4, _7
    branch _8, bb7, bb8
bb7:
    trap integer overflow at 10:32
bb8:
    _9 = add _4, _7
    return _9
}

func f1 fibIterative(_0: i64) -> i64 {
    _1: i64
    _2: i64
    _3: i64
    _4: bool
    _5: bool
    _6: i64
    _7: i64
    _8: bool
    _9: i64
bb0:
    _1 = 0_i64
    _2 = 1_i64
    _3 = 0_i64
    goto bb1
bb1:
    _4 = lt _3, _0
    branch _4, bb2, bb3
bb2:
    _5 = overflows add _1, _2
    branch _5, bb4, bb5
bb3:
    return _1
bb4:
    trap integer overflow at 18:29
bb5:
    _6 = add _1, _2
    _7 = _6
    _1 = _2
    _2 = _7
    _8 = overflows add _3, 1_i64
    branch _8, bb6, bb7
bb6:
    trap integer overflow at 21:11
bb7:
    _9 = add _3, 1_i64
    _3 = _9
    goto bb1
}

func f2 main() -> () {
    _0: i64
    _1: bool
    _2: i64
    _3: bool
    _4: i64
    _5: i64
    _6: i64
    _7: bool
bb0:
    _0 = 0_i64
    goto bb1
bb1:
    _1 = le _0, 20_i64
    branch _1, bb2, bb3
bb2:
    print _0
    print ": "
    _2 = call f1(_0)
    print _2
    print newline
    _3 = overflows add _0, 1_i64
    branch _3, bb4, bb5
bb3:
    _5 = call f0(20_i64)
    _6 = call f1(20_i64)
    _7 = eq _5, _6
    print _7
    print newline
    return
bb4:
    trap integer overflow at 32:11
bb5:
    _4 = add _0, 1_i64
    _0 = _4
    goto bb1
}
