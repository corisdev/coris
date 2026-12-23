import { createFileRoute, Link } from '@tanstack/react-router';
import type { ReactNode } from 'react';
import { AppWindow } from '@/components/app-window';
import { Icon } from '@/components/icon';
import { InstallCommand } from '@/components/install-command';
import { Lockup } from '@/components/logo';
import { appName, repoUrl } from '@/lib/shared';
import landingCss from '@/styles/landing.css?url';

export const Route = createFileRoute('/')({
  head: () => ({ links: [{ rel: 'stylesheet', href: landingCss }] }),
  component: Home,
});

function Doc({ to, children }: { to: string; children: ReactNode }) {
  return (
    <Link to="/docs/$" params={{ _splat: to }}>
      {children}
    </Link>
  );
}

function Home() {
  return (
    <div className="landing">
      <header className="site-head wrap">
        <Link to="/" aria-label={`${appName} home`}>
          <Lockup />
        </Link>
        <nav aria-label="Main">
          <Doc to="">Docs</Doc>
          <a href={`${repoUrl}/releases`}>Releases</a>
          <a href={repoUrl}>GitHub</a>
        </nav>
      </header>

      <main>
        <section className="hero wrap">
          <h1>
            Run agents in parallel. <br />
            Review what they changed. <br />
            Merge it.
          </h1>
          <div className="hero-side">
            <p>
              Coris is a native desktop app for working with coding agents such as Claude Code and
              Codex. Each one gets its own branch, asks before it acts, and hands you a diff.
            </p>
            <InstallCommand />
            <p className="fine">
              Early alpha for macOS and Linux. Free and open source, Apache-2.0.{' '}
              <Doc to="install">Install notes</Doc>
            </p>
          </div>
        </section>

        <div className="stage">
          <div className="wrap">
            <AppWindow />
            <p className="fine center">
              An illustration with sample data. Pick a session, or answer the agent.
            </p>
          </div>
        </div>

        <section className="graph wrap" aria-label="How it works">
          <Step
            lane="fork"
            title="One task, one worktree"
            figure={<CompareFigure />}
            more={<Doc to="agents/parallel">Running agents in parallel</Doc>}
          >
            <p>
              Every session can work on its own branch in its own git worktree, so agents never step
              on each other or on your working copy. The sidebar shows which ones need you.
            </p>
            <p>
              Not sure which agent will do better? Give up to four the same task, compare the
              results, and keep one.
            </p>
          </Step>
          <Step
            lane="commit"
            title="Read it like a pull request"
            figure={<ReviewFigure />}
            more={<Doc to="agents/review">Reviewing changes</Doc>}
          >
            <p>
              Keep or reject the agent's work by hunk, by file or by turn. Comment on lines and send
              all your comments back as one message.
            </p>
            <p>
              Went the wrong way? Each message has a checkpoint: go back to the code as it was before
              you sent it, or fork a new session from there.
            </p>
          </Step>
          <Step
            lane="merge"
            title="Finish in the same window"
            figure={<GraphFigure />}
            more={<Doc to="git/graph">The Git Graph</Doc>}
          >
            <p>
              Stage by hunk, commit, and resolve conflicts in a three-way merge editor. Rebase
              interactively from a graph of every commit, yours and the agents'.
            </p>
            <p>An agent can draft the commit message or the pull request. You decide what is sent.</p>
          </Step>
        </section>

        <section className="rules">
          <div className="wrap rules-grid">
            <div>
              <h2>Nothing runs until you say so</h2>
              <p>
                Opening a folder starts nothing in it. When an agent asks to do something, your
                settings allow it, refuse it, or leave it to you. A Deny beats an Allow.
              </p>
              <p>
                A repository cannot mark itself as trusted or loosen your rules. Agents sign in with
                their own command-line tools, and Coris stores no API keys for them.
              </p>
              <p className="more">
                <Doc to="agents/permissions">Permissions and trust</Doc>
              </p>
            </div>
            <PermissionsFigure />
          </div>
        </section>

        <section className="tools wrap">
          <h2>The rest of your work is here too</h2>
          <ul>
            {tools.map((t) => (
              <li key={t.to}>
                <Doc to={t.to}>{t.name}</Doc>
                <p>{t.text}</p>
              </li>
            ))}
          </ul>
        </section>

        <section className="get">
          <div className="wrap get-grid">
            <div>
              <h2>Try it on a branch you can throw away</h2>
              <p>
                Coris is an early alpha: expect bugs, and changes between versions. It can
                update itself once installed.
              </p>
            </div>
            <div>
              <InstallCommand />
              <p>
                <b>Linux</b> x86_64 with glibc 2.39 or newer: Ubuntu 24.04, Debian 13, Fedora 40 and
                later. No root needed.
              </p>
              <p>
                <b>macOS</b> on Apple silicon or Intel. The app is not notarized yet, so{' '}
                <Doc to="install">read this first</Doc> if you download the zip yourself.
              </p>
            </div>
          </div>
        </section>
      </main>

      <footer className="site-foot wrap">
        <Lockup />
        <nav aria-label="Footer">
          <Doc to="">Docs</Doc>
          <Doc to="reference/shortcuts">Shortcuts</Doc>
          <a href={`${repoUrl}/blob/main/CHANGELOG.md`}>Changelog</a>
          <a href={`${repoUrl}/issues`}>Issues</a>
          <a href={`${repoUrl}/blob/main/LICENSE`}>License</a>
        </nav>
        <p>
          Built in Rust with GPUI. Icons are Codicons by Microsoft, CC BY 4.0. Claude Code and Codex
          belong to their owners.
        </p>
      </footer>
    </div>
  );
}

const tools = [
  {
    to: 'editor/editing',
    name: 'Editor',
    text: 'Tabs, splits, blame, and previews of images and Markdown.',
  },
  {
    to: 'editor/language-servers',
    name: 'Language servers',
    text: 'Errors, hover, completion and definitions, off until you turn them on for a folder.',
  },
  {
    to: 'editor/search',
    name: 'Search and quick open',
    text: 'Text across every folder. Files, sessions, symbols and commands from one field.',
  },
  {
    to: 'editor/terminal',
    name: 'Terminal',
    text: "Your shell beside the chat, or the agent's own command-line interface.",
  },
  {
    to: 'editor/tasks',
    name: 'Tasks',
    text: 'Cargo, npm scripts, justfile, Makefile and more. Send a failed run to the agent.',
  },
  {
    to: 'editor/timeline',
    name: 'Timeline',
    text: "A file's commits, agent edits and your saves in one list. Restore any of them.",
  },
  {
    to: 'agents/mcp',
    name: 'MCP servers',
    text: 'Add them once, choose the tools, and new sessions get them.',
  },
  {
    to: 'agents/worktrees',
    name: 'Worktree setup',
    text: 'Copy .env files, install dependencies and give every worktree its own port.',
  },
  {
    to: 'agents/custom',
    name: 'Your own agents',
    text: 'Add any agent that speaks the Agent Client Protocol.',
  },
];

function Step(props: {
  lane: 'fork' | 'commit' | 'merge';
  title: string;
  children: ReactNode;
  figure: ReactNode;
  more: ReactNode;
}) {
  return (
    <div className={`step ${props.lane}`}>
      <div className="rail" aria-hidden>
        <i className="lane l1" />
        <i className="lane l2" />
        <i className="lane l3" />
        {props.lane === 'fork' && (
          <svg viewBox="0 0 120 120">
            <path className="s2" d="M20 0C20 60 60 40 60 120" />
            <path className="s3" d="M20 0C20 70 100 30 100 120" />
          </svg>
        )}
        {props.lane === 'merge' && (
          <svg viewBox="0 0 120 120">
            <path className="s2" d="M60 0C60 80 20 60 20 120" />
            <path className="s3" d="M100 0C100 90 20 50 20 120" />
          </svg>
        )}
        <i className="node" />
      </div>
      <div className="step-text">
        <h2>{props.title}</h2>
        {props.children}
        <p className="more">{props.more}</p>
      </div>
      <div className="figure">{props.figure}</div>
    </div>
  );
}

function CompareFigure() {
  return (
    <table className="compare">
      <caption>Fix flaky cart test: two attempts</caption>
      <thead>
        <tr>
          <td />
          <th scope="col">
            <span className="blue">A</span> Claude Code
          </th>
          <th scope="col">
            <span className="purple">B</span> Codex
          </th>
        </tr>
      </thead>
      <tbody>
        <tr>
          <th scope="row">Branch</th>
          <td>
            <code>agent/cart</code>
          </td>
          <td>
            <code>agent/cart-b</code>
          </td>
        </tr>
        <tr>
          <th scope="row">Changes</th>
          <td>
            <span className="a">+6</span> <span className="d">-2</span>
          </td>
          <td>
            <span className="a">+31</span> <span className="d">-12</span>
          </td>
        </tr>
        <tr>
          <th scope="row">Tests</th>
          <td className="a">42 passed</td>
          <td className="d">1 failed</td>
        </tr>
        <tr>
          <th scope="row">Time</th>
          <td>4 min</td>
          <td>7 min</td>
        </tr>
      </tbody>
    </table>
  );
}

function ReviewFigure() {
  return (
    <div className="review">
      <div className="fig-head">
        <code>src/routes/orders.rs</code>
        <span className="push fig-actions">
          <b>Keep</b>
          <b>Reject</b>
        </span>
      </div>
      <pre>
        <span>{'  41  pub async fn refund(\n'}</span>
        <span className="add">{'+ 42      Path(id): Path<OrderId>,\n'}</span>
        <span className="add">{'+ 43      Json(body): Json<RefundRequest>,\n'}</span>
        <span>{'  44  ) -> Result<Json<Refund>> {\n'}</span>
        <span className="del">{'- 45      let amount = body.amount;\n'}</span>
        <span className="add">{'+ 45      let amount = body.amount.unwrap_or(order.total);\n'}</span>
      </pre>
      <div className="review-comment">
        <Icon name="comment" />
        <p>
          <b>You</b> on line 45
          <br />
          Subtract what was already refunded, and add a test for two partial refunds.
        </p>
      </div>
      <div className="fig-foot">
        1 comment in 1 file <span className="push link">Send to Claude Code</span>
      </div>
    </div>
  );
}

const commits: { text: string; tag?: [string, string]; x: number; color: string }[] = [
  { text: 'Merge agent/refund', tag: ['main', 'green'], x: 16, color: 'green' },
  { text: 'Cover partial refunds', tag: ['agent/refund', 'blue'], x: 40, color: 'blue' },
  { text: 'Stabilise cart test', tag: ['agent/cart', 'purple'], x: 64, color: 'purple' },
  { text: 'Add refund endpoint', x: 40, color: 'blue' },
  { text: 'Release 0.4', x: 16, color: 'green' },
];

function GraphFigure() {
  return (
    <div className="commits">
      <svg width="84" height="220" viewBox="0 0 84 220" fill="none" strokeWidth="2" aria-hidden>
        <path className="green" d="M16 0V220" />
        <path className="blue" d="M16 22C34 22 40 34 40 66V154C40 184 16 178 16 198" />
        <path className="purple" d="M64 110V154C64 188 16 176 16 198" />
        {commits.map((c, i) => (
          <circle key={c.text} className={c.color} cx={c.x} cy={22 + i * 44} r="5" />
        ))}
      </svg>
      <ol>
        {commits.map((c) => (
          <li key={c.text}>
            <span>{c.text}</span>
            {c.tag && <code className={`tag ${c.tag[1]}`}>{c.tag[0]}</code>}
          </li>
        ))}
      </ol>
    </div>
  );
}

// The values a new user has (`PermissionValues::default`).
const actions: [string, 'Allow' | 'Ask' | 'Deny'][] = [
  ['Read files in the workspace', 'Allow'],
  ['Edit files in the workspace', 'Ask'],
  ['Run terminal commands', 'Ask'],
  ['Use the network', 'Ask'],
  ['Push to a remote', 'Ask'],
  ['Read or write outside the workspace', 'Deny'],
];

function PermissionsFigure() {
  return (
    <table className="permissions">
      <caption>What an agent may do in a new install</caption>
      <tbody>
        {actions.map(([name, level]) => (
          <tr key={name}>
            <th scope="row">{name}</th>
            <td className={level.toLowerCase()}>{level}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}
