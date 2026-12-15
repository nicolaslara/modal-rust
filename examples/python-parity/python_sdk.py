"""Run the versioned cases through Modal Python. No live calls by default."""

import argparse
import json
from contextlib import nullcontext
from pathlib import Path

import modal

app = modal.App("rust-parity-python")


@app.function(retries=1)
def quote(item):
    if item["units"] < 0:
        raise ValueError(f"negative units for {item['id']}")
    return {"id": item["id"], "cents": item["units"] * item["price"]}


@app.cls()
class Counter:
    @modal.enter()
    def start(self):
        self.total = 0

    @modal.method()
    def add(self, units):
        self.total += units
        return self.total


def evaluate(case, remote):
    operation = case["op"]
    value = case["input"]
    if operation == "quote":
        try:
            return quote.remote(value) if remote else quote.local(value)
        except ValueError as exc:
            return {"error": str(exc)}
    if operation == "map":
        if remote:
            return list(quote.map(value))
        return [quote.local(item) for item in value]
    if operation == "counter" and not remote:
        counter = Counter()
        return [counter.add.local(units) for units in value]
    raise ValueError(f"unsupported operation {operation}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--remote", action="store_true", help="run a live Modal app")
    args = parser.parse_args()
    if modal.__version__ not in {"1.7.0", "1.6.4"}:
        raise RuntimeError(f"expected modal 1.7.0 or 1.6.4, found {modal.__version__}")
    suite = json.loads(Path(__file__).with_name("cases-v1.json").read_text(encoding="utf-8"))
    if suite["version"] != 1:
        raise ValueError("unsupported case format")

    results = {}
    with app.run() if args.remote else nullcontext():
        for case in suite["cases"]:
            if args.remote and case["op"] == "counter":
                continue
            name = case["name"]
            actual = evaluate(case, args.remote)
            if actual != case["expected"]:
                raise AssertionError(f"{name}: expected {case['expected']!r}, got {actual!r}")
            results[name] = actual
    print(json.dumps({"sdk": modal.__version__, "results": results}))


if __name__ == "__main__":
    main()
