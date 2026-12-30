"""Writes the synthetic terminal output samples. Nothing in them is real output of a person or a project."""

from pathlib import Path

HERE = Path(__file__).parent / "terminal_samples"
ESC = "\x1b"
SPINNER = "✳✢✶✻✽"


def cargo_test():
    out = [f"{ESC}[1m{ESC}[32m   Compiling{ESC}[0m sample v0.1.0 (/work/sample)\r\n"]
    for done in range(0, 181, 3):
        out.append(f"{ESC}[1m{ESC}[36m    Building{ESC}[0m [{'=' * (done // 9):<20}] {done}/180: sample\r")
    out.append(f"{ESC}[K{ESC}[1m{ESC}[32m    Finished{ESC}[0m `test` profile in 41.20s\r\n\r\nrunning 160 tests\r\n")
    for index in range(158):
        out.append(f"test store::case_{index:03}_keeps_its_order ... {ESC}[32mok{ESC}[m\r\n")
        if index == 70:
            out.append(f"test store::rejects_a_foreign_key ... {ESC}[31mFAILED{ESC}[m\r\n")
    out.append("test store::handles_an_error ... ok\r\n\r\nfailures:\r\n\r\n---- store::rejects_a_foreign_key stdout ----\r\n")
    out.append("thread 'store::rejects_a_foreign_key' panicked at src/store.rs:88:9:\r\nassertion `left == right` failed\r\n  left: 3\r\n right: 2\r\n\r\n")
    out.append(f"test result: {ESC}[31mFAILED{ESC}[m. 159 passed; 1 failed; 0 ignored; finished in 2.31s\r\n\r\nerror: test failed, to rerun pass `--lib`\r\n")
    return "".join(out)


def agent_screen(ink):
    """An Agent at work that ends with a question for permission."""
    out = [f"{ESC}[2J{ESC}[H" if not ink else ""]
    log = ["● I will look at the store first.", "● Read(src/store.rs)", "  ⎿  Read 212 lines", "● The order comes from a hash map.", "● Update(src/store.rs)", "  ⎿  Added 4 lines, removed 2 lines"]
    box = ["─" * 78, "❯ ", "─" * 78, "  esc to interrupt · 38% context left"]
    drawn = 0
    for frame in range(60):
        done = log[: 1 + frame // 10]
        spin = f"{SPINNER[frame % 5]} Sorting… ({frame + 3}s · ↑ {1.1 + frame / 10:.1f}k tokens)"
        screen = [*done, "", spin, "", *box]
        if ink:
            out.append(f"{ESC}[2K{ESC}[1A" * drawn + f"{ESC}[2K{ESC}[G")
            out.append("\r\n".join(f"{ESC}[38;5;174m{line}{ESC}[39m" for line in screen))
            drawn = len(screen) - 1
        else:
            for row, line in enumerate(screen, 1):
                out.append(f"{ESC}[{row};1H{ESC}[38;5;174m{line}{ESC}[39m{ESC}[K")
    ask = [*log, "", "Bash command", "  cargo test --lib store", "Do you want to proceed?", "❯ 1. Yes", "  2. Yes, and do not ask again for cargo test", "  3. No, and tell the Agent what to do differently"]
    if ink:
        out.append(f"{ESC}[2K{ESC}[1A" * drawn + f"{ESC}[2K{ESC}[G" + "\r\n".join(ask))
    else:
        out.append(f"{ESC}[2J" + "".join(f"{ESC}[{row};1H{line}" for row, line in enumerate(ask, 1)))
    return "".join(out)


def quota():
    out = [f"{ESC}]0;Agent{ESC}\\"]
    for step in range(30):
        out.append(f"\r{SPINNER[step % 5]} Thinking… ({step}s)")
    out.append(f"\r{ESC}[K{ESC}[31mYou've hit your weekly limit · resets Jan 4, 9am{ESC}[0m\r\n")
    out.append(f"{ESC}]7501;state=blocked:kind=quota:reason=Weekly limit reached{ESC}\\")
    out.append("What do you want to do?\r\n❯ 1. Stop and wait for limit to reset\r\n  2. Upgrade your plan\r\n")
    return "".join(out)


def retries():
    out = ["starting worker\r\n"]
    out += ["waiting for database on port 5432\r\n"] * 120
    out.append("connection refused, giving up\r\n\r\n\r\n\r\nworker stopped with exit code 7\r\n")
    return "".join(out)


def download():
    out = ["Resolving packages\r\n"]
    for done in range(0, 101):
        out.append(f"\r{ESC}[2K{'█' * (done // 5)}{'░' * (20 - done // 5)} {done}% {done * 1.3:.1f} MB")
    out.append("\r\nadded 412 packages in 9s\r\n")
    return "".join(out)


def distinct_log():
    """Every line says something else, and it is short: nothing to gain."""
    return "".join(f"commit {index * 7919 % 100003:05x} change number {index} of module {'abcdefgh'[index % 8]}\n" for index in range(60))


if __name__ == "__main__":
    HERE.mkdir(exist_ok=True)
    samples = {"cargo-test": cargo_test(), "agent-relative": agent_screen(True), "agent-absolute": agent_screen(False), "quota": quota(), "retries": retries(), "download": download(), "distinct-log": distinct_log()}
    for name, text in samples.items():
        (HERE / f"{name}.ansi").write_bytes(text.encode())
        print(name, len(text.encode()))
