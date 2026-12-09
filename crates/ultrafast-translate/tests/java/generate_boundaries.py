#!/usr/bin/env python3
"""Regenerate the standalone, dynamically evaluated numeric boundary cases.

Each class has its own JVM entry point. Values pass through method parameters so
attribution cannot fold the operation being tested into a preset stdout string.
"""
from pathlib import Path

OUT = Path(__file__).parent

GROUPS = {
    "IntOverflow": ("int", "int", [
        ("MaxAdd", "2147483647", "1", "+"), ("MinSub", "-2147483648", "1", "-"),
        ("NegMul", "-2147483648", "-1", "*"), ("Square", "46341", "46341", "*"),
        ("UnsignedHigh", "-1", "0", ">>>"), ("WrapLeft", "1073741824", "2", "<<"),
        ("TwoMins", "-2147483648", "-2147483648", "+"), ("PosNeg", "2147483647", "-9", "-"),
        ("TimesMax", "2147483647", "2147483647", "*"), ("ZeroSubMin", "0", "-2147483648", "-"),
        ("ZeroMulMin", "0", "-2147483648", "*"), ("BytesProduct", "65535", "65535", "*"),
        ("LowOnes", "65535", "-65536", "|"), ("HighClear", "-1", "2147483647", "&"),
        ("InvertMin", "-1", "-2147483648", "^"),
    ]),
    "IntDivision": ("int", "int", [
        ("MinNegOne", "-2147483648", "-1", "/"), ("MinRemainder", "-2147483648", "-1", "%"),
        ("PositiveByNegative", "7", "-3", "/"), ("NegativeByPositive", "-7", "3", "/"),
        ("NegativeByNegative", "-7", "-3", "/"), ("PositiveRemNegative", "7", "-3", "%"),
        ("NegativeRemPositive", "-7", "3", "%"), ("NegativeRemNegative", "-7", "-3", "%"),
        ("ZeroDividend", "0", "9", "/"), ("SmallByBig", "1", "2147483647", "/"),
        ("NegativeLessThanDivisor", "-1", "2147483647", "%"), ("MaxByMin", "2147483647", "-2147483648", "/"),
        ("DivideZero", "11", "0", "/"), ("RemainderZero", "11", "0", "%"), ("ZeroByZero", "0", "0", "/"),
    ]),
    "LongBoundary": ("long", "long", [
        ("MaxAdd", "9223372036854775807L", "1L", "+"), ("MinSub", "-9223372036854775808L", "1L", "-"),
        ("MinNegOne", "-9223372036854775808L", "-1L", "/"), ("MinRemainder", "-9223372036854775808L", "-1L", "%"),
        ("Square", "3037000500L", "3037000500L", "*"), ("SignMove", "1L", "63L", "<<"),
        ("Mask64", "1L", "64L", "<<"), ("MaskNegative", "1L", "-1L", "<<"),
        ("Arithmetic", "-9223372036854775808L", "63L", ">>"), ("Logical", "-9223372036854775808L", "63L", ">>>"),
        ("LogicalExtrema", "-1L", "1L", ">>>"), ("BigShift", "-1L", "4294967297L", ">>>"),
        ("Non32Bit", "4294967296L", "4294967296L", "|"), ("DivideZero", "9223372036854775807L", "0L", "/"),
        ("RemainderZero", "-9223372036854775808L", "0L", "%"),
    ]),
    "IntShift": ("int", "long", [
        ("WidthMinusOne", "1", "31L", "<<"), ("Width", "1", "32L", "<<"),
        ("WidthPlusOne", "1", "33L", "<<"), ("NegativeOne", "1", "-1L", "<<"),
        ("NegativeWidth", "1", "-32L", "<<"), ("NegativeBeyondWidth", "1", "-33L", "<<"),
        ("LongWidth", "1", "64L", "<<"), ("LongMin", "1", "-9223372036854775808L", "<<"),
        ("HighBit", "-2147483648", "31L", ">>>"), ("SignExtend", "-2147483648", "31L", ">>"),
        ("SignMask", "-1", "64L", ">>"), ("MinusOneUnsigned", "-1", "1L", ">>>"),
        ("UnsignedWidth", "-1", "32L", ">>>"), ("PositiveUnsigned", "2147483647", "33L", ">>>"),
        ("TakeLowBits", "1024", "4294967306L", ">>"),
    ]),
    "MixedPromotion": ("int", "long", [
        ("Plus", "2147483647", "2L", "+"), ("Product", "2147483647", "2L", "*"),
        ("SubtractMin", "-2147483648", "1L", "-"), ("SignExtendAnd", "-1", "4294967296L", "&"),
        ("SignExtendXor", "-1", "4294967296L", "^"), ("Compare", "-2147483648", "2147483648L", "<"),
        ("Equal", "2147483647", "2147483647L", "=="), ("NotEqual", "-1", "4294967295L", "!="),
        ("DoubleWidthDivide", "-2147483648", "-1L", "/"), ("DoubleWidthRemainder", "-2147483648", "-4294967296L", "%"),
        ("GreaterThan", "1", "-9223372036854775808L", ">"), ("AtMost", "-2147483648", "-2147483648L", "<="),
        ("AtLeast", "-2147483648", "-2147483649L", ">="), ("SignExtendOr", "-2147483648", "4294967297L", "|"),
        ("LongSignBit", "-1", "-9223372036854775808L", "+"),
    ]),
}

CASTS = {
    "Byte": ("byte", "(int)", [-257, -256, -255, -129, -128, -127, 126, 127, 128, 129, 255, 256, 257, -2147483648, 2147483647]),
    "Short": ("short", "(int)", [-65537, -65536, -65535, -32769, -32768, -32767, 32766, 32767, 32768, 32769, 65535, 65536, 65537, -2147483648, 2147483647]),
    "Char": ("char", "(int)", [-65537, -65536, -65535, -1, 0, 1, 127, 256, 55295, 55296, 56320, 57344, 65535, 65536, 128515]),
    "Int": ("int", "", [-9223372036854775808, -4294967297, -4294967296, -4294967295, -2147483649, -2147483648, -2147483647, -1, 0, 1, 2147483647, 2147483648, 4294967295, 4294967296, 9223372036854775807]),
}

BOOLEAN = [
    ("AndFalseFalse", "false", "false", "a & rhs(b)"),
    ("AndFalseTrue", "false", "true", "a & rhs(b)"),
    ("OrTrueTrue", "true", "true", "a | rhs(b)"),
    ("OrFalseTrue", "false", "true", "a | rhs(b)"),
    ("XorTrueTrue", "true", "true", "a ^ rhs(b)"),
    ("XorFalseTrue", "false", "true", "a ^ rhs(b)"),
    ("ShortAnd", "false", "true", "a && rhs(b)"),
    ("LongAnd", "true", "false", "a && rhs(b)"),
    ("ShortOr", "true", "false", "a || rhs(b)"),
    ("LongOr", "false", "true", "a || rhs(b)"),
    ("Equals", "true", "true", "a == rhs(b)"),
    ("NotEquals", "true", "false", "a != rhs(b)"),
    ("Negate", "true", "false", "!a || rhs(b)"),
    ("TernaryLeft", "true", "false", "a ? rhs(b) : rhs(true)"),
    ("TernaryRight", "false", "false", "a ? rhs(b) : rhs(true)"),
]


def emit(name, body):
    source = "// Generated by generate_boundaries.py.\nclass " + name + " {\n" + body + "}\n"
    (OUT / (name + ".java")).write_text(source, encoding="utf-8")


def main():
    for group, (left, right, cases) in GROUPS.items():
        for suffix, a, b, op in cases:
            result = (
                "boolean" if op in {"<", ">", "<=", ">=", "==", "!="}
                else left if op in {"<<", ">>", ">>>"}
                else right
            )
            emit(group + suffix, f"""    static {result} apply({left} a, {right} b) {{ return a {op} b; }}
    public static void main(String[] args) {{
        try {{ System.out.println(apply({a}, {b})); }}
        catch (ArithmeticException e) {{ System.out.println("division by zero"); }}
    }}
""")
    for group, (primitive, output, inputs) in CASTS.items():
        for i, value in enumerate(inputs):
            emit(f"Narrow{group}{i:02}", f"""    static {primitive} narrow(long a) {{ return ({primitive}) a; }}
    public static void main(String[] args) {{ System.out.println({output} narrow({value}L)); }}
""")
    for suffix, a, b, expression in BOOLEAN:
        emit("Boolean" + suffix, f"""    static boolean rhs(boolean value) {{ System.out.print("rhs:"); return value; }}
    static boolean apply(boolean a, boolean b) {{ return {expression}; }}
    public static void main(String[] args) {{ System.out.println(apply({a}, {b})); }}
""")


if __name__ == "__main__":
    main()
