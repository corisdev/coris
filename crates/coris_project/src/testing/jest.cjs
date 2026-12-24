// Tells Coris how each test ends, beside the project's own output. Written by
// Coris into its data folder; without CORIS_TEST_RUN it does nothing.
// The form: specs/077-test-explorer/contracts/reporter.md in Coris's source.

const run = process.env.CORIS_TEST_RUN

const plain = (text) => String(text).replace(/\x1b\[[0-9;]*m/g, '')
// The tools hold back what is written with `process.stdout.write`.
const write = (text) => Object.getPrototypeOf(process.stdout).write.call(process.stdout, text)
const cut = (text, max) => (text === undefined ? undefined : plain(text).slice(0, max))

function tell(event) {
  if (!run) return
  try {
    let json = ''
    for (let max = 4000; max > 100; max /= 2) {
      const errors = event.errors?.map((e) => ({
        ...e,
        message: cut(e.message, max),
        expected: cut(e.expected, max / 2),
        actual: cut(e.actual, max / 2),
      }))
      json = JSON.stringify({ ...event, errors, message: cut(event.message, max) })
      // Only ASCII: a terminal may take a byte of another character for an end.
      json = json.replace(/[^\x20-\x7e]/g, (c) => '\\u' + c.charCodeAt(0).toString(16).padStart(4, '0'))
      if (json.length < 60000) break
    }
    if (json.length < 60000) write(`\x1b]7077;${run};${json}\x07`)
  } catch {
    // The user's run goes on without Coris.
  }
}

function shown(value) {
  if (value === undefined) return undefined
  return typeof value === 'string' ? JSON.stringify(value) : require('util').inspect(value, { depth: 4 })
}

function errors(result) {
  const text = result.failureMessages?.[0]
  if (text === undefined) return []
  const found = plain(text)
  // The message ends where the stack begins.
  const start = found.search(/\n\s+at /)
  let place
  for (const line of found.split('\n')) {
    const at = /^\s+at (?:.*\()?((?:\/|[A-Za-z]:\\)[^()]*):(\d+):\d+\)?$/.exec(line)
    if (at && !at[1].includes('node_modules')) {
      place = at
      break
    }
  }
  const values = result.failureDetails?.[0]?.matcherResult
  return [
    {
      message: (start < 0 ? found : found.slice(0, start)).replace(/^Error: /, ''),
      expected: shown(values?.expected),
      actual: shown(values?.actual),
      file: place?.[1],
      line: place && Number(place[2]),
    },
  ]
}

const STATES = { passed: 'passed', failed: 'failed' }

module.exports = class {
  constructor() {
    // How often each test of a file was told of: names may be the same.
    this.told = new Map()
  }

  onTestCaseStart(test, info) {
    if (info?.ancestorTitles) {
      tell({ event: 'start', file: test.path, names: [...info.ancestorTitles, info.title] })
    }
  }

  onTestCaseResult(test, result) {
    this.end(test.path, result)
  }

  end(file, result) {
    try {
      const names = [...result.ancestorTitles, result.title]
      const key = JSON.stringify([file, names])
      this.told.set(key, (this.told.get(key) ?? 0) + 1)
      tell({
        event: 'end',
        file,
        names,
        state: STATES[result.status] ?? 'skipped',
        line: result.location?.line,
        ms: result.duration ?? undefined,
        errors: result.status === 'failed' ? errors(result) : [],
      })
    } catch {
      // As above.
    }
  }

  onTestResult(test, { testResults, testExecError, failureMessage }) {
    if (testExecError) {
      tell({ event: 'file', file: test.path, message: failureMessage || testExecError.message || 'failed' })
    }
    // Some versions tell only here, of all tests or of the skipped ones.
    for (const result of testResults ?? []) {
      const key = JSON.stringify([test.path, [...result.ancestorTitles, result.title]])
      const left = this.told.get(key) ?? 0
      if (left > 0) this.told.set(key, left - 1)
      else {
        this.end(test.path, result)
        this.told.set(key, 0)
      }
    }
  }

  onRunComplete(_, results) {
    tell({
      event: 'done',
      passed: results.numPassedTests,
      failed: results.numFailedTests,
      skipped: results.numPendingTests + results.numTodoTests,
    })
  }
}
