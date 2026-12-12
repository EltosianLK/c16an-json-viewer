# Security Policy

## Supported versions

Only the **latest release** receives security fixes. Please update before reporting.

| Version | Supported |
|---|---|
| Latest release | ✅ |
| Older releases | ❌ |

## What counts as a vulnerability

c16an JSON Viewer opens files that may come from untrusted sources. Relevant reports include:

- A crafted JSON file (or archive) that causes **memory corruption, out-of-bounds read/write,
  arbitrary code execution**, or reads/writes files outside what the user opened
- Crashes or unbounded memory/CPU use triggered by a small crafted file (denial of service)
- Path traversal when extracting or opening archives
- Issues in the release binaries or the release workflow (supply chain)

Ordinary crashes on malformed input that do not have a security impact can be reported as normal bugs.

## How to report

**Do not open a public issue.** Use GitHub's private reporting:
**Security → [Report a vulnerability](../../security/advisories/new)**.

Please include:

- Version / commit and OS
- Steps to reproduce, ideally with a minimal sample file (or a script that generates it)
- The impact you observed or expect

## What to expect

- Acknowledgement within **7 days**
- An assessment and, if confirmed, a fix plan within **30 days**
- Credit in the release notes and the security advisory, unless you prefer to stay anonymous

Please give us a reasonable time to release a fix before disclosing publicly.
