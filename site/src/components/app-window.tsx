import { type ReactNode, useState } from 'react';
import { Icon } from '@/components/icon';

type Id = 'refund' | 'cart' | 'copy';
type Decision = 'Allowed once' | 'Always allowed' | 'Denied';

const files: { name: string; depth: number; dir?: boolean; state?: 'M' | 'A' | 'U' }[] = [
  { name: 'api', depth: 0, dir: true },
  { name: 'src', depth: 1, dir: true },
  { name: 'routes', depth: 2, dir: true },
  { name: 'mod.rs', depth: 3, state: 'M' },
  { name: 'orders.rs', depth: 3, state: 'M' },
  { name: 'payments.rs', depth: 3, state: 'A' },
  { name: 'main.rs', depth: 2 },
  { name: 'models.rs', depth: 2, state: 'M' },
  { name: 'tests', depth: 1, dir: true },
  { name: 'refund.rs', depth: 2, state: 'U' },
  { name: 'Cargo.toml', depth: 1 },
  { name: 'web', depth: 0, dir: true },
  { name: 'infra', depth: 0, dir: true },
];

/** The main window, after `Main.dc.html` in shoal-design, with its sample data. */
export function AppWindow() {
  const [selected, setSelected] = useState<Id>('refund');
  const [decision, setDecision] = useState<Decision>();
  const [answer, setAnswer] = useState<string>();
  const waiting = Number(!decision) + Number(!answer);

  const sessions: {
    id: Id;
    folder: string;
    title: string;
    agent: string;
    branch: string;
    state: ReactNode;
  }[] = [
    {
      id: 'refund',
      folder: 'api',
      title: 'Add refund endpoint',
      agent: 'Claude Code',
      branch: 'agent/refund',
      state: decision ? <Dot on={decision !== 'Denied'} /> : <b className="chip ask">Approve</b>,
    },
    {
      id: 'cart',
      folder: 'web',
      title: 'Fix flaky cart test',
      agent: 'Codex',
      branch: 'agent/cart-test',
      state: <Dot on />,
    },
    {
      id: 'copy',
      folder: 'web',
      title: 'Checkout copy review',
      agent: 'Claude Code',
      branch: 'agent/copy',
      state: answer ? <Dot on /> : <b className="chip answer">Answer</b>,
    },
  ];
  const session = sessions.find((s) => s.id === selected)!;

  return (
    <div className="app" role="group" aria-label="A sample Coris window you can click">
      <div className="app-title">
        <Icon name="search" /> shop-platform (Workspace)
      </div>

      <div className="app-sessions">
        <div className="app-head">
          Sessions
          {waiting > 0 && (
            <b className="chip ask round">{waiting === 1 ? '1 needs you' : `${waiting} need you`}</b>
          )}
          <span className="push">
            <Icon name="add" />
          </span>
        </div>
        {sessions.map((s, i) => (
          <div key={s.id} className="app-session-slot">
            {s.folder !== sessions[i - 1]?.folder && <p className="app-folder">{s.folder}</p>}
            <button
              type="button"
              className="app-session"
              aria-pressed={s.id === selected}
              onClick={() => setSelected(s.id)}
            >
              <span className="app-session-title">{s.title}</span>
              {s.state}
              <span className="app-session-sub">
                {s.agent} · <code>{s.branch}</code>
              </span>
            </button>
          </div>
        ))}
      </div>

      <div className="app-chat">
        <div className="app-tabs">
          <span className="on">Chat</span>
          <span>Terminal</span>
          <span>
            orders.rs <i className="m">M</i>
          </span>
          <span>Git Graph</span>
        </div>
        <div className="app-chat-body">
          <div className="app-chat-head">
            <strong>{session.title}</strong>
            <span className="tag">{session.agent}</span>
            <code className="tag">{session.branch}</code>
            <span className="tag">own worktree</span>
          </div>

          {selected === 'refund' && (
            <>
              <p className="app-user">
                Add POST /orders/:id/refund. Support partial refunds and cover it with tests.
              </p>
              <ol className="app-steps">
                <li>I'll add the handler next to get_order and put the payment call in payments.rs.</li>
                <li className="plan">
                  <span className="done">Add the refund handler and the payments module</span>
                  <span className="done">Cover partial refunds with tests</span>
                  <span className={decision && decision !== 'Denied' ? 'done' : ''}>
                    Run the tests and fix what fails
                  </span>
                </li>
                <li className="ok">
                  Read 2 files, created a file, edited a file <i className="a">+51</i>
                </li>
                {decision && decision !== 'Denied' && (
                  <li className="ok">
                    Ran <code>cargo test -p api refund</code>
                  </li>
                )}
              </ol>
              {decision ? (
                <div className="app-card settled">
                  <span>
                    <code>cargo test -p api refund</code>
                  </span>
                  <span className={decision === 'Denied' ? 'd' : 'a'}>{decision}</span>
                  <button type="button" onClick={() => setDecision(undefined)}>
                    Ask again
                  </button>
                </div>
              ) : (
                <div className="app-card">
                  <p>Claude Code wants to run a command</p>
                  <pre>cargo test -p api refund</pre>
                  <div className="app-buttons">
                    <button
                      type="button"
                      className="primary"
                      onClick={() => setDecision('Allowed once')}
                    >
                      Allow once
                    </button>
                    <button type="button" onClick={() => setDecision('Always allowed')}>
                      Always allow cargo test
                    </button>
                    <button type="button" onClick={() => setDecision('Denied')}>
                      Deny
                    </button>
                  </div>
                </div>
              )}
            </>
          )}

          {selected === 'cart' && (
            <>
              <p className="app-user">
                The cart total test fails about one run in ten. Find out why and fix it.
              </p>
              <ol className="app-steps">
                <li>The test reads the total before the debounced update has run.</li>
                <li className="ok">
                  Read 4 files, edited a file <i className="a">+6</i> <i className="d">-2</i>
                </li>
                <li className="ok">
                  Ran <code>pnpm test cart</code>
                </li>
                <li className="busy">Running it 50 more times to be sure…</li>
              </ol>
            </>
          )}

          {selected === 'copy' && (
            <>
              <p className="app-user">Review the checkout copy and make the errors easier to act on.</p>
              <ol className="app-steps">
                <li className="ok">
                  Read 6 files, edited 2 files <i className="a">+14</i>
                </li>
                <li>One message can go two ways, so I need you to pick.</li>
              </ol>
              {answer ? (
                <div className="app-card settled">
                  <span>{answer}</span>
                  <span className="a">Answered</span>
                  <button type="button" onClick={() => setAnswer(undefined)}>
                    Ask again
                  </button>
                </div>
              ) : (
                <div className="app-card question">
                  <p>What should a declined card say?</p>
                  <div className="app-buttons stacked">
                    {['Your bank declined this card. Try another one.', 'Payment failed. Try again.'].map(
                      (text) => (
                        <button key={text} type="button" onClick={() => setAnswer(text)}>
                          {text}
                        </button>
                      ),
                    )}
                  </div>
                </div>
              )}
            </>
          )}

          <div className="app-composer">
            <span>Ask {session.agent}</span>
            <span className="tag">{session.agent}</span>
            <span className="send">
              <Icon name="arrow-up" />
            </span>
          </div>
        </div>
      </div>

      <div className="app-files">
        <div className="app-head">shop-platform</div>
        {files.map((f) => (
          <div
            key={f.name}
            className={`app-file ${f.state ?? ''}`}
            style={{ paddingLeft: 12 + f.depth * 14 }}
          >
            <Icon name={f.dir ? 'folder' : 'file'} />
            {f.name}
            {f.state && <span className="push">{f.state}</span>}
          </div>
        ))}
        <div className="app-bar">
          <Icon name="files" />
          <Icon name="search" />
          <Icon name="source-control" />
          <Icon name="run-all" />
          <Icon name="history" />
        </div>
      </div>
    </div>
  );
}

function Dot({ on }: { on: boolean }) {
  return <span className={`dot ${on ? 'on' : ''}`} aria-label={on ? 'Running' : 'Idle'} role="img" />;
}
