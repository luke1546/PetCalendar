---
name: release
description: Release PetCalendar to GitHub in one pass (version bump, Rust build, tests, installer, portable exe, checksums, commit, tag, push, GitHub release). Use when the user asks to release, deploy or 배포/릴리즈 a version (e.g. "5.0.1 릴리즈", "릴리즈해줘").
---

# PetCalendar release (5.x, Rust)

Everything mechanical is done by `tools/release.ps1`. Your job is only: pick the version, write the notes, run the script, report the link. The app is `rust/`; `desktop/` is the old 4.x, kept for its assets and for the update checks.

## 1. Version
- Use the version the user names. Otherwise take the newest `v*` tag without a suffix (`git tag --list 'v*' --sort=-v:refname`) and bump the patch number (5.0.0 → 5.0.1); a batch of new features bumps the minor (5.0.x → 5.1.0).
- The script stops if `origin/main` has commits this branch lacks: `git merge --ff-only origin/main` first (releases also happen from other sessions).
- Do not edit version numbers by hand; the script does it.

## 2. Notes: `docs/releases/v<version>.md`
Korean, for users, short, in 해요체. Look at `git log --oneline <last tag>..HEAD`, `git diff --stat <last tag>` and uncommitted changes to see what changed, then follow this shape:

```markdown
펫 캘린더 v5.0.1입니다. <한 줄 요약>

## <변경 묶음 제목>

- <사용자가 체감하는 변화, 무엇이 어떻게 달라졌는지>

## 다운로드

- **`PetCalendar-Setup-5.0.1.exe`**: 설치판이에요. 기존 설치 위에 그대로 설치하면 일정과 설정이 유지돼요.
- **`PetCalendar-Portable-5.0.1.exe`**: 설치 없이 이 파일 하나로 실행돼요.

Windows 10 이상 x64용이에요. 체크섬은 `SHA256SUMS.txt`에서 확인할 수 있어요.
```
The script refuses notes that do not name both files with the right version.

## 3. Run (one command)
```powershell
.\tools\release.ps1 -Version 5.0.1 -Title "<short English commit summary>"
```
- Check `git status --short` first. Every changed tracked file is committed automatically, so nothing unrelated may be among them. New files need `-Add path1,path2`; never add unrelated untracked files (`v5-preview/`, the preview zip and its notes stay out).
- Run it in the background and wait for the result; do not poll. Calendar windows and "펫 캘린더 QA" shortcuts appear for a moment during the checks: tell the user.
- `-DryRun` builds and checks everything, commits nothing and puts the version files back; notes are optional for it. `-SkipTests` only if the user asks for speed and the checks already passed this session on the same code.
- Checks alone: `.\rust\tests\all.ps1`.
- If the cat or another pet changed, look at it in the running app too: the checks do not judge how it looks.
- Commits use GitHub's no-reply address, whatever git is configured with. Keep it so.

## 4. Report
Reply in Korean with the release URL the script prints, the asset sizes, and what was in it. If the script stopped, say at which step. Before "Committing" nothing has changed; before "Pushing" there may be a local commit and tag; after it, see what is on GitHub before trying again.
