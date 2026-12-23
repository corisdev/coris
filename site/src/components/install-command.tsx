import { useState } from 'react';
import { Icon } from '@/components/icon';
import { installCommand } from '@/lib/shared';

export function InstallCommand() {
  const [copied, setCopied] = useState(false);

  async function copy() {
    await navigator.clipboard.writeText(installCommand);
    setCopied(true);
    setTimeout(() => setCopied(false), 1500);
  }

  return (
    <div className="install-command">
      <code>{installCommand}</code>
      <button type="button" onClick={copy} aria-label="Copy the install command">
        <Icon name={copied ? 'check' : 'copy'} />
        <span aria-live="polite">{copied ? 'Copied' : 'Copy'}</span>
      </button>
    </div>
  );
}
