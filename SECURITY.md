# Security Policy

## Supported versions

Only the latest [release](https://github.com/nullbyte6/koi/releases) and the `main` branch receive
security fixes.

## Reporting a vulnerability

**Do not open a public issue, pull request or discussion about a vulnerability.**

Report it privately from the repository's
[Security tab](https://github.com/nullbyte6/koi/security/advisories/new). If that is not available,
write to [sargent.pointed453@passinbox.com](mailto:sargent.pointed453@passinbox.com).

Include:

- What an attacker could do, and what they need to do it.
- The steps to reproduce it, or a proof of concept.
- Your version of Koi and Windows, and the model you used.
- The relevant lines of the logs in `%USERPROFILE%\.koi\log`, without private data.

## What to expect

Koi is maintained in spare time, so these are goals rather than guarantees:

- An acknowledgement within 7 days.
- A first assessment within 14 days.
- News on the fix until it is released.

Please give the fix time to be released before disclosing the problem. You will be credited in the
advisory unless you prefer not to be.

## Scope

Koi can run PowerShell, work with files and read web pages, so these are of particular interest:

- External content, such as a web page or an attached file, that makes Koi act without the
  permission it should ask for.
- Bypassing the **Ask** or **Automatic** permission modes.
- Tool calls that are not logged.
- Data leaving the computer other than through web searches and media.

These are known and documented behaviour, not vulnerabilities:

- PowerShell commands are not sandboxed unless you press **Allow isolated**. Escaping that
  isolation is a vulnerability.
- Reading files in the working folder never asks.

Problems in Ollama, the models or other dependencies belong to their own projects, unless the way
Koi uses them causes the problem.
