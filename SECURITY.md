# Security

Report a vulnerability privately with GitHub's **Report a vulnerability** button (Security tab),
not in a public issue. Say what you found, how to reproduce it, the version and platform. You'll
get an answer within a week.

What `rra` does on purpose: it runs the drivers you give it (the original program and the port),
builds the port when you run `mutants` or `gate`, and lets an MCP client run those same commands.
Running `rra` on a repository you don't trust is like running that repository's code yourself.
That alone isn't a vulnerability.

In scope, for example: `rra` writing outside the repository it was pointed at, the ledger
accepting an edited or reordered history as intact, `ledger verify` accepting a forged approval
signature, or an MCP tool doing something its description doesn't say.
