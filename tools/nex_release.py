import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import tomllib

UPSTREAM = "degenview/degenview"
FORK = "Nexiiv74/degenview"
UPSTREAM_SIGNER = "nicoswd@gmail.com"
NEX_SIGNER = "360707028+nexiiv74@users.noreply.github.com"
NUMBER = r"(0|[1-9][0-9]*)"
VERSION = re.compile(rf"{NUMBER}\.{NUMBER}\.{NUMBER}(?:-rc\.{NUMBER})?")
SHA = re.compile(r"[a-f0-9]{40}")


def run(*args):
    return subprocess.check_output(args, text=True).strip()


def api(endpoint, *args):
    return json.loads(run("gh", "api", endpoint, *args))


def output(**values):
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as file:
        for name, value in values.items():
            file.write(f"{name}={value}\n")


def version_key(version):
    match = VERSION.fullmatch(version)
    if not match:
        raise ValueError(f"Invalid release version {version!r}")
    major, minor, patch, rc = match.groups()
    return int(major), int(minor), int(patch), (rc is None), int(rc or 0)


def verified_tag(repo, tag, signer):
    reference = api(f"repos/{repo}/git/ref/tags/{tag}")["object"]
    if reference["type"] != "tag" or not SHA.fullmatch(reference["sha"]):
        raise SystemExit(f"{tag} needs a signed annotated tag")
    signed = api(f"repos/{repo}/git/tags/{reference['sha']}")
    verification = signed.get("verification") or {}
    target = signed["object"]
    if (
        signed["tag"] != tag
        or target["type"] != "commit"
        or not SHA.fullmatch(target["sha"])
        or verification.get("verified") is not True
        or verification.get("reason") != "valid"
        or signed["tagger"]["email"].lower() != signer
    ):
        raise SystemExit(f"{tag} was not verified for {signer}")
    return target["sha"], reference["sha"]


def fetch_tag(repo, tag, commit, tag_object):
    run("git", "fetch", "--no-tags", f"https://github.com/{repo}.git", f"refs/tags/{tag}")
    # Check the object as well as the commit to reject a change of tag or signature after verification.
    if run("git", "rev-parse", "FETCH_HEAD") != tag_object or run(
        "git", "rev-parse", "FETCH_HEAD^{commit}"
    ) != commit:
        raise SystemExit(f"{tag} moved after verification")


def ancestor(commit, ref):
    check = subprocess.run(["git", "merge-base", "--is-ancestor", commit, ref], check=False)
    if check.returncode not in (0, 1):
        check.check_returncode()
    return check.returncode == 0


def plan():
    pages = api(f"repos/{UPSTREAM}/releases?per_page=100", "--paginate", "--slurp")
    eligible = [
        release["tag_name"]
        for page in pages
        for release in page
        if not release["draft"]
        and release.get("immutable") is True
        and (release["author"] or {}).get("login") == "github-actions[bot]"
        and release["tag_name"].startswith("v")
        and VERSION.fullmatch(release["tag_name"][1:])
    ]
    if not eligible:
        raise SystemExit("No published, immutable upstream releases matched the release scheme")
    tag = max(eligible, key=lambda tag: version_key(tag[1:]))
    commit, tag_object = verified_tag(UPSTREAM, tag, UPSTREAM_SIGNER)
    fetch_tag(UPSTREAM, tag, commit, tag_object)
    base = run("git", "rev-parse", "HEAD")
    if ancestor(commit, base):
        print(f"{tag} is already in Nex main")
    else:
        output(tag=tag, commit=commit, tag_object=tag_object, base=base)


def merge_candidate(tag, commit, tag_object, base):
    if (
        not tag.startswith("v")
        or not VERSION.fullmatch(tag[1:])
        or not all(SHA.fullmatch(sha) for sha in (commit, tag_object, base))
        or run("git", "rev-parse", "HEAD") != base
    ):
        raise SystemExit("Candidate inputs do not identify the planned merge")
    fetch_tag(UPSTREAM, tag, commit, tag_object)
    subprocess.run(
        [
            "git", "-c", "user.name=github-actions[bot]",
            "-c", "user.email=41898282+github-actions[bot]@users.noreply.github.com",
            "merge", "--no-ff", "--no-edit", commit,
        ],
        check=True,
    )
    tree = run("git", "rev-parse", "HEAD^{tree}")
    output(tree=tree)
    return tree


def propose(tag, commit, tag_object, base, expected_tree):
    if run("git", "ls-remote", "origin", "refs/heads/main").split()[0] != base:
        raise SystemExit("Nex main changed during validation. Run Nex upstream check again.")
    if merge_candidate(tag, commit, tag_object, base) != expected_tree:
        raise SystemExit("The proposed merge differs from the tested tree")
    branch = f"nex/upstream-{tag}"
    remote_ref = f"refs/heads/{branch}"
    if run("git", "ls-remote", "origin", remote_ref):
        # A reviewer may have added commits to that branch. Keep their work intact.
        print(f"Candidate branch already exists: {branch}")
    else:
        subprocess.run(["gh", "auth", "setup-git"], check=True)
        subprocess.run(["git", "push", "origin", f"HEAD:{remote_ref}"], check=True)
    branches = api(
        f"repos/{FORK}/pulls?state=all&head=Nexiiv74:{branch}&base=main"
    )
    if branches:
        print(f"Candidate already has a pull request: {branches[0]['html_url']}")
        return
    # If an earlier run pushed the branch but could not open the PR, its tree must still
    # match the one tested by this run.
    run("git", "fetch", "--no-tags", "origin", remote_ref)
    if run("git", "rev-parse", "FETCH_HEAD^{tree}") != expected_tree:
        raise SystemExit(f"{branch} has changed. Review it before opening a PR.")
    subprocess.run(
        [
            "gh", "pr", "create", "--repo", FORK, "--base", "main", "--head", branch,
            "--draft", "--title", f"Merge upstream {tag} into Nex",
            "--body",
            f"Upstream tag: {tag} ({commit})\n\n"
            f"Tested merge tree: {expected_tree}\n\n"
            "Windows updater and profile tests, the Nex release build, and the isolated launch check passed. "
            "Review the merge before signing a Nex release tag.",
        ],
        check=True,
    )


def verify_nex_release(tag):
    if not tag.startswith("nex-v") or not VERSION.fullmatch(tag[5:]):
        raise SystemExit("Use nex-vMAJOR.MINOR.PATCH or nex-vMAJOR.MINOR.PATCH-rc.N")
    if api(f"repos/{FORK}/immutable-releases").get("enabled") is not True:
        raise SystemExit("Enable immutable releases in the fork before publishing")
    commit, tag_object = verified_tag(FORK, tag, NEX_SIGNER)
    fetch_tag(FORK, tag, commit, tag_object)
    if not ancestor(commit, "HEAD"):
        raise SystemExit(f"{tag} does not name a commit on Nex main")
    cargo = tomllib.loads(run("git", "show", f"{commit}:Cargo.toml"))["package"]
    if cargo["version"] != tag[5:]:
        raise SystemExit(f"{tag} does not match the tagged Cargo.toml version")
    output(tag=tag, commit=commit, tag_object=tag_object)


def main():
    parser = argparse.ArgumentParser(description="Verify and prepare DegenView Nex updates.")
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("plan")
    for command in ("merge", "propose"):
        candidate = commands.add_parser(command)
        for arg in ("tag", "commit", "tag_object", "base"):
            candidate.add_argument(arg)
        if command == "propose":
            candidate.add_argument("tree")
    commands.add_parser("verify-release").add_argument("tag")
    args = parser.parse_args()
    if args.command == "plan":
        plan()
    elif args.command == "verify-release":
        verify_nex_release(args.tag)
    elif args.command == "merge":
        merge_candidate(args.tag, args.commit, args.tag_object, args.base)
    else:
        propose(args.tag, args.commit, args.tag_object, args.base, args.tree)


if __name__ == "__main__":
    main()
