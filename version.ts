import { execFileSync } from 'node:child_process';

// Every commit to main is a release: its version is when it was made, Amsterdam time, as YYYY.MM.DD.HHmm. The app
// shows it, and the core cuts it into the parts it makes, built with it as SNUGRACK_VERSION.
const made = new Date(Number(process.env.SOURCE_DATE_EPOCH ?? execFileSync('git', ['log', '-1', '--pretty=%ct'])) * 1000);
const at = Object.fromEntries(
  new Intl.DateTimeFormat('en', { timeZone: 'Europe/Amsterdam', year: 'numeric', month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit', hourCycle: 'h23' })
    .formatToParts(made)
    .map(({ type, value }) => [type, value]),
);
export const version = `${at.year}.${at.month}.${at.day}.${at.hour}${at.minute}`;

if (import.meta.main) console.log(version);
