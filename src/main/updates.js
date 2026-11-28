'use strict';

/** Compare "1.2.3" style versions. */
function newer(a, b) {
  const pa = String(a).replace(/^v/, '').split(/[.-]/).map((x) => parseInt(x, 10) || 0);
  const pb = String(b).replace(/^v/, '').split(/[.-]/).map((x) => parseInt(x, 10) || 0);
  for (let i = 0; i < Math.max(pa.length, pb.length); i++) {
    if ((pa[i] || 0) !== (pb[i] || 0)) return (pa[i] || 0) > (pb[i] || 0);
  }
  return false;
}

/** Latest GitHub release if it is newer than `current`, else null. Never throws. */
async function checkForUpdate(repo, current, fetchImpl = fetch) {
  try {
    const res = await fetchImpl(`https://api.github.com/repos/${repo}/releases/latest`, { headers: { Accept: 'application/vnd.github+json' } });
    if (!res.ok) return null;
    const j = await res.json();
    if (!j.tag_name || !newer(j.tag_name, current)) return null;
    return { version: j.tag_name.replace(/^v/, ''), url: j.html_url };
  } catch {
    return null;
  }
}

module.exports = { checkForUpdate, newer };
