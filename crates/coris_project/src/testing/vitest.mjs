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

function names(test) {
  const names = [test.name]
  for (let at = test.parent; at && at.type === 'suite'; at = at.parent) names.unshift(at.name)
  return names
}

// Vitest 3 gives the stack as text only.
function frames(e) {
  if (e.stacks) return e.stacks
  const found = plain(e.stack ?? '').matchAll(/^\s+at (?:.*\()?(?:file:\/\/)?((?:\/|[A-Za-z]:\\)[^()\n]*):(\d+):\d+\)?$/gm)
  return [...found].map(([, file, line]) => ({ file, line: Number(line) }))
}

function error(e) {
  const at = frames(e).find((s) => !s.file.includes('node_modules'))
  const shown = (v) => (v === undefined || v === null || typeof v === 'string' ? (v ?? undefined) : JSON.stringify(v))
  return {
    message: e.message ?? String(e),
    expected: shown(e.expected),
    actual: shown(e.actual),
    file: at?.file,
    line: at?.line,
  }
}

const quiet = (tell) => {
  try {
    tell()
  } catch {
    // As above.
  }
}

export default class {
  // Files and groups whose failure was told of.
  failures = new Set()

  onTestCaseReady(test) {
    quiet(() => tell({ event: 'start', file: test.module.moduleId, names: names(test) }))
  }

  onTestCaseResult(test) {
    quiet(() => {
      const result = test.result()
      tell({
        event: 'end',
        file: test.module.moduleId,
        names: names(test),
        state: result.state,
        line: test.location?.line,
        ms: test.diagnostic()?.duration,
        errors: result.errors?.slice(0, 1).map(error),
      })
    })
  }

  onTestSuiteResult(suite) {
    quiet(() => this.failed(suite, suite.module.moduleId))
  }

  onTestModuleEnd(module) {
    quiet(() => this.failed(module, module.moduleId))
  }

  failed(of, file) {
    const [first] = of.errors()
    if (!first || this.failures.has(of.id)) return
    this.failures.add(of.id)
    tell({ event: 'file', file, message: first.message ?? String(first) })
  }

  onTestRunEnd(modules) {
    quiet(() => {
      const done = { event: 'done', passed: 0, failed: 0, skipped: 0 }
      for (const module of modules) {
        // Vitest 3 says it of a file that does not load only here.
        this.failed(module, module.moduleId)
        for (const test of module.children.allTests()) {
          const { state } = test.result()
          if (state in done) done[state] += 1
        }
      }
      tell(done)
    })
  }
}
