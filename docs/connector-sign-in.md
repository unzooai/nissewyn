# Signing in to connected services

Settings › Connectors. A pasted key still works everywhere; signing in replaces
it where the service allows it.

| Service | Signing in | What agents then use |
| --- | --- | --- |
| GitHub | an account of the GitHub CLI (`gh`), or a new one with a one-time code | GitHub's hosted MCP server |
| Linear | in the browser | `mcp.linear.app` |
| Notion | in the browser | `mcp.notion.com` (no `npx` needed) |
| Jira & Confluence | in the browser | `mcp.atlassian.com` (no `uvx` needed) |
| Stripe | a restricted key is suggested; the browser works too | `mcp.stripe.com` |
| Custom | in the browser, if the server supports MCP authorization | the given address |

Code: `unterm/unterm-settings/src/connectors.rs` and `connectors/` (`oauth.rs`,
`gh.rs`, `attempt.rs`); `app/connector-sign-in.tsx`.

## In the browser

The flow of the MCP authorization specification: the server says who signs
people in, Nissewyn registers itself there, and the answer comes back to a port
on `127.0.0.1` that is open only while the person signs in (PKCE, `state`, and
the issuer where the service states it). None of our servers is involved.

- The sign-in is kept in the system credential store, never in a file. Without a
  credential store it is not kept and connecting fails.
- It renews itself. The service and each agent's bridge share it, so renewing is
  done by one program at a time.
- Disconnecting deletes it here and asks the service to revoke it.
- For Atlassian only Jira, Confluence and search are asked for, and nothing that
  deletes.
- Hosted servers name their tools differently from the local ones, so each has
  its own table of which tools only read. Unlisted tools ask the person.

## GitHub

GitHub's sign-in takes only registered apps, so the GitHub CLI's is used. `gh`
keeps the key; Nissewyn asks for it when needed and holds it in memory for two
minutes. A sign-in started here does not change which account `gh` uses in the
person's own terminal. If `gh` is missing, the page offers to install it in a
visible terminal (`winget` or `brew`) or links to its website.

`gh`'s key reaches every repository the account can. For only some repositories,
paste a fine-grained key.
