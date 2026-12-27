"""从 pool.txt 里抽三十样、三十对：python3 tests/exam/draw.py 提交编号"""
import random, sys
top, two = open("tests/exam/pool.txt", encoding="utf8").read().split("[单样]\n")[1].split("\n[两样]\n")
dice = random.Random(sys.argv[1])
for part in (top, two):
    print("\n".join(dice.sample([x for x in part.split("\n") if x], 30)), end="\n\n")
