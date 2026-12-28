// Makes the LevelDB fixture for host::electron_data: a throwaway Electron
// profile whose localStorage holds the values of the first case of
// docs/rewrite/fixtures/electron-export.json, written from a file:// page (the
// origin a packaged Agent Studio uses). Never touches a real profile.
//
//   npx electron app-rs/crates/host/tests/fixtures/make-electron-profile.cjs /tmp/ase-electron-XXXX
//   cp -R "/tmp/ase-electron-XXXX/Local Storage/leveldb" app-rs/crates/host/tests/fixtures/electron-leveldb
//
// Some keys are written twice and one is removed, so the log holds overwrites
// and a deletion like a real profile's.

const { app, BrowserWindow } = require('electron')
const fs = require('fs')
const path = require('path')

const dir = process.argv[2]
if (!dir || !dir.startsWith('/tmp/')) {
  console.error('usage: electron make-electron-profile.cjs /tmp/<new dir>')
  process.exit(2)
}
fs.mkdirSync(dir, { recursive: true })
app.setPath('userData', dir)

const fixture = require(path.join(__dirname, '../../../../../docs/rewrite/fixtures/electron-export.json'))
const values = fixture.cases[0].expected.localStorage

app.whenReady().then(async () => {
  const page = path.join(dir, 'page.html')
  fs.writeFileSync(page, '<!doctype html><title>fixture</title>')
  const win = new BrowserWindow({ show: false })
  await win.loadFile(page)
  const script = `
    localStorage.setItem('agent-studio.characters', '{"state":{"characters":[],"assignments":{}},"version":3}');
    localStorage.setItem('scratch.removed', 'gone');
    for (const [k, v] of Object.entries(${JSON.stringify(values)})) if (v !== null) localStorage.setItem(k, v);
    localStorage.removeItem('scratch.removed');
    localStorage.setItem('other.latin1', 'caf\\u00e9');
    localStorage.setItem('other.utf16', 'Ti\\u1ebfng Vi\\u1ec7t \\u2318 \\u{1F680}');
    localStorage.length`
  const n = await win.webContents.executeJavaScript(script)
  console.log(`origin ${await win.webContents.executeJavaScript('location.origin')}, ${n} keys`)
  win.close()
  // localStorage reaches disk when the profile shuts down.
  setTimeout(() => app.quit(), 500)
})
