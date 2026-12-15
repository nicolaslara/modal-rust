def _make_scheduled_handler(name):
    def scheduled(*args):
        # A timer supplies no arguments. Explicit Rust calls still carry both.
        if not args:
            return handler(name, "{}")
        if len(args) != 2 or args[0] != name:
            raise TypeError(f"expected a timer tick or an explicit call to {name!r}")
        return handler(name, args[1])

    return scheduled
