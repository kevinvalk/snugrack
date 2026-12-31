import { spawnSync } from 'node:child_process';

// A source archive can supply the build time without a Git checkout.
const git = (...args: string[]) => spawnSync('git', args, { encoding: 'utf8' }).stdout?.trimEnd() ?? '';
const log = git('log', '--format=%ct %H %s').split('\n').filter(Boolean).map((line) => line.split(' '));
const epoch = process.env.SOURCE_DATE_EPOCH ?? log[0]?.[0];
if (!epoch) throw new Error('Build from a Git checkout or set SOURCE_DATE_EPOCH.');
const timeZone = 'Europe/Amsterdam';
const made = new Date(Number(epoch) * 1000);
const at = Object.fromEntries(
  new Intl.DateTimeFormat('en', { timeZone, year: 'numeric', month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit', hourCycle: 'h23' })
    .formatToParts(made)
    .map(({ type, value }) => [type, value]),
);
export const version = `${at.year}.${at.month}.${at.day}.${at.hour}${at.minute}`;

// Only the public owner and repository belong in the site. A remote URL can include credentials.
const repository = process.env.GITHUB_REPOSITORY
  ?? git('remote', 'get-url', 'origin').match(/github\.com[/:]([\w.-]+\/[\w.-]+?)(?:\.git)?$/)?.[1];
const month = new Intl.DateTimeFormat('en', { timeZone, month: 'long', year: 'numeric' });
export const changelog = {
  source: repository ? `https://github.com/${repository}` : null,
  commits: log.map(([time, id, ...words]) => {
    const subject = words.join(' ').replace(/^(feat|fix|perf|refactor|chore|docs|test|ci|build)(\([^)]+\))?!?:\s+/, '');
    return { id, month: month.format(Number(time) * 1000), subject: subject || id.slice(0, 7) };
  }),
};

if (import.meta.main) console.log(version);
