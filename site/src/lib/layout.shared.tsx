import type { BaseLayoutProps } from 'fumadocs-ui/layouts/shared';
import { Lockup } from '@/components/logo';
import { repoUrl } from './shared';

export function baseOptions(): BaseLayoutProps {
  return { nav: { title: <Lockup /> }, githubUrl: repoUrl };
}
