#!/usr/bin/env node
// Prints the "Thanks" section of a release: the people who committed to it and the people who
// reported the issues it closed, since the previous published release. The release workflow
// appends it to the release notes. Anyone who is a maintainer (MAINTAINERS below) or a bot is
// left out. It never fails the release: on any API problem it prints a warning and nothing.
//
// Environment: GITHUB_REPOSITORY (owner/name), GITHUB_SHA (the commit being released),
// GITHUB_TOKEN (read access to contents and issues), and optionally RELEASE_VERSION
// (the version being released, so its own tag is not taken as the previous release).

import { fileURLToPath } from 'node:url';

export const MAINTAINERS = new Set(['miskibin', 'stinstinstin-bit']);

const loginLink = login => `[${login}](https://github.com/${login})`;

/** Logins of a list of GitHub users, minus maintainers and bots, first-seen order, no duplicates. */
export function people(users, exclude = MAINTAINERS) {
  const seen = new Set();
  for (const u of users) {
    const login = u?.login;
    if (!login || u.type === 'Bot' || login.endsWith('[bot]') || exclude.has(login)) continue;
    seen.add(login);
  }
  return [...seen];
}

/** The "### Thanks" markdown, or '' when nobody is left to thank. */
export function thanksSection({ contributors, reporters }) {
  const lines = [];
  if (contributors.length) {
    lines.push(`Thank you to everyone who contributed code and fixes to this release: ${contributors.map(loginLink).join(', ')}.`);
  }
  if (reporters.length) {
    lines.push(`Thank you to everyone who reported the issues this release fixes: ${reporters.map(loginLink).join(', ')}.`);
  }
  return lines.length ? ['### Thanks', '', lines.join('\n\n')].join('\n') : '';
}

/** Issues (not pull requests) closed as completed, whose closing time falls in [since, until].
 *  An issue closed as "not planned" or as a duplicate was not fixed, so its reporter is not thanked for a fix. */
export function closedIssuesBetween(issues, since, until) {
  return issues.filter(i => {
    if (i.pull_request || !i.closed_at || i.state_reason !== 'completed') return false;
    const t = Date.parse(i.closed_at);
    return t >= since && t <= until;
  });
}

async function api(path, token) {
  const res = await fetch(`https://api.github.com/${path}`, {
    headers: { Accept: 'application/vnd.github+json', Authorization: `Bearer ${token}`, 'X-GitHub-Api-Version': '2022-11-28' },
  });
  if (!res.ok) throw new Error(`GitHub API ${path}: HTTP ${res.status}`);
  return res.json();
}

async function paged(path, token) {
  const out = [];
  for (let page = 1; page <= 20; page++) {
    const sep = path.includes('?') ? '&' : '?';
    const batch = await api(`${path}${sep}per_page=100&page=${page}`, token);
    out.push(...batch);
    if (batch.length < 100) break;
  }
  return out;
}

async function main() {
  const repo = process.env.GITHUB_REPOSITORY;
  const token = process.env.GITHUB_TOKEN;
  const head = process.env.GITHUB_SHA;
  const current = process.env.RELEASE_VERSION ? `v${process.env.RELEASE_VERSION}` : null;
  if (!repo || !token || !head) throw new Error('GITHUB_REPOSITORY, GITHUB_TOKEN and GITHUB_SHA are required');

  const releases = (await paged(`repos/${repo}/releases`, token))
    .filter(r => !r.draft && !r.prerelease && r.tag_name !== current);
  const previous = releases.sort((a, b) => Date.parse(b.published_at) - Date.parse(a.published_at))[0];
  if (!previous) return ''; // first release: nothing to thank yet

  // The compare endpoint returns at most 250 commits per page; page it so a long gap loses nobody.
  const commits = [];
  let compare;
  for (let page = 1; page <= 20; page++) {
    compare = await api(`repos/${repo}/compare/${previous.tag_name}...${head}?per_page=100&page=${page}`, token);
    commits.push(...compare.commits);
    if (compare.commits.length < 100 || commits.length >= compare.total_commits) break;
  }
  if (!commits.length) return '';
  const contributors = people(commits.map(c => c.author));

  // Issues are bounded by the same commits, not by publication times: a release is published
  // hours after its notes are written (signing), and an issue closed in between must still land
  // in exactly one release. The slack covers an issue closed a moment after its fix was merged.
  const since = Date.parse(compare.base_commit.commit.committer.date);
  const until = Date.parse(commits[commits.length - 1].commit.committer.date) + 10 * 60 * 1000;
  const issues = await paged(`repos/${repo}/issues?state=closed&since=${new Date(since).toISOString()}`, token);
  const reporters = people(closedIssuesBetween(issues, since, until).map(i => i.user));

  return thanksSection({ contributors, reporters });
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  main()
    .then(section => { if (section) process.stdout.write(section + '\n'); })
    .catch(err => {
      // thanks are a courtesy: a failed lookup must not block the release
      console.error(`::warning::release thanks skipped: ${err.message}`);
    });
}
