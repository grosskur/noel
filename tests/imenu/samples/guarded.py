"""Module doc.
def in_docstring():
class InDoc:
"""

import os

if TYPE_CHECKING:
    def guarded():
        pass

try:
    def in_try():
        pass
except ImportError:
    pass

@decorator
def decorated():
    pass

class A:
    x = """
def in_string():
"""
    @property
    def prop(self):
        def inner():
            def innermost():
                pass
        return 1

    class Nested:
        async def amethod(self):
            pass

def outer():
    if x:
        def cond_inner():
            pass
    return 1

def f(a,
      b):
    pass

def   spaced  ():
    pass

class B(Base, metaclass=M): pass
def oneliner(): return 1
lambda_f = lambda: 1
def Ünï(): pass
