def decide(variables, switches, now, usage):
    return {
        "state": "normal", "variables": dict(variables),
        "reason": None, "record": None, "refusal": None,
    }
