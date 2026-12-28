import os
os.environ["FOO"]="/foo"
from cookiecutter import config
cases=["$FOO/x","${FOO}/x","$NOPE/x","~/x","a//b/../c","$FOO$FOO","$","100$/x","${NOPE}","relative/$FOO", "$FOO-", "$$FOO"]
for c in cases:
    try: r=config._expand_path(c)
    except Exception as e: r="EXC "+repr(e)
    print(repr(c),"->",repr(r))
