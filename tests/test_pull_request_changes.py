"""The required checks report on every pull request, and a job is skipped only if its part is unchanged."""
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = ROOT / "tools" / "pull_request_changes.sh"
ENV = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}


class PullRequestChangesTest(unittest.TestCase):
    def relevant(self, changed_file, event="pull_request", commits=2):
        with tempfile.TemporaryDirectory() as directory:
            def git(*arguments):
                subprocess.run(["git", "-c", "user.name=test", "-c", "user.email=test@example.org",
                                "-c", "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null", *arguments],
                               cwd=directory, env=ENV, check=True, capture_output=True)
            git("init", "-q")
            for number in range(commits):
                file = Path(directory, changed_file if number else "start")
                file.parent.mkdir(parents=True, exist_ok=True)
                file.write_text("x", encoding="utf-8")
                git("add", ".")
                git("commit", "-q", "-m", "x")
            output = Path(directory, "output")
            subprocess.run([SCRIPT, "core", "vertrag"], cwd=directory, check=True, capture_output=True,
                           env={**ENV, "GITHUB_EVENT_NAME": event, "GITHUB_OUTPUT": str(output)})
            return output.read_text(encoding="utf-8").strip()

    def test_only_a_change_to_the_part_counts(self):
        self.assertEqual("relevant=true", self.relevant("core/src/main.rs"))
        self.assertEqual("relevant=false", self.relevant("android/app/x.kt"))
        self.assertEqual("relevant=false", self.relevant("core/docs/x.md"))

    def test_doubt_counts_as_a_change(self):
        self.assertEqual("relevant=true", self.relevant("android/app/x.kt", event="push"))
        self.assertEqual("relevant=true", self.relevant("android/app/x.kt", commits=1))

    def test_no_workflow_filters_pull_requests_by_path(self):
        for file in (ROOT / ".github" / "workflows").glob("*.y*ml"):
            self.assertNotRegex(file.read_text(encoding="utf-8"), r"(?m)^  pull_request:.*\n    paths", file.name)


if __name__ == "__main__":
    unittest.main()
