export const appName = 'Coris';
export const docsRoute = '/docs';
export const repoUrl = 'https://github.com/shoaldev/coris';
export const siteUrl = 'https://shoaldev.github.io/coris';

// Only pre-releases exist until 0.1.0. When it is out, this is
// `curl -fsSL ${siteUrl}/install.sh | sh`.
export const installCommand = `curl -fsSL ${siteUrl}/install.sh | CORIS_CHANNEL=preview sh`;
