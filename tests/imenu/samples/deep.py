class A:
    def prop(self):
        def inner():
            def innermost():
                pass
        return 1

    def other(self):
        pass
