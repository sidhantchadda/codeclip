import type {gsap} from 'gsap';
import {onSceneSeek, sceneDuration} from '../scene-updates';
export const TOOLKIT_VERSION = '0.13.0';
export type Role = 'surface' | 'highlight' | 'secondary' | 'connector' | 'muted';
interface Point {x: number; y: number}
export interface Endpoint {
  element: HTMLElement;
  side?: 'center' | 'top' | 'right' | 'bottom' | 'left';
}
export interface ConnectorNode {
  element: HTMLDivElement;
  draw: {progress: number};
  move(element: HTMLElement, options: {timeline: gsap.core.Timeline; at: number; speed?: 'normal' | 'slow'; cornerRadius?: number}): {duration: number; end: number};
}

// Clamp fillets so short segments and coincident endpoints remain valid.
function roundedPath(input:Point[],radius:number):string {
  const points=input.filter((p,i,a)=>!i||p.x!==a[i-1]!.x||p.y!==a[i-1]!.y);
  const first=points[0]!;
  let d=`M ${first.x} ${first.y}`;
  for(let i=1;i<points.length-1;i++) {
    const previous=points[i-1]!,corner=points[i]!,next=points[i+1]!;
    const before=Math.hypot(corner.x-previous.x,corner.y-previous.y),after=Math.hypot(next.x-corner.x,next.y-corner.y);
    const r=Math.min(radius,before/2,after/2);
    const entry={x:corner.x+(previous.x-corner.x)*r/before,y:corner.y+(previous.y-corner.y)*r/before};
    const exit={x:corner.x+(next.x-corner.x)*r/after,y:corner.y+(next.y-corner.y)*r/after};
    d+=` L ${entry.x} ${entry.y} Q ${corner.x} ${corner.y} ${exit.x} ${exit.y}`;
  }
  const last=points[points.length-1]!;d+=` L ${last.x} ${last.y}`;
  return d;
}

/** Ordinary HTML owns composition; the toolkit owns connections and travel only. */
export function createToolkit(root: HTMLElement) {
  const doc=root.ownerDocument;
  const trips=new WeakMap<HTMLElement,{at:number;end:number;timeline:gsap.core.Timeline}[]>();
  const translations=new WeakMap<HTMLElement,Point>();
  function check(element: HTMLElement) {
    if(element===root||!root.contains(element)) throw Error('Connector elements must be children of this scene');
  }
  function scenePoint(x:number,y:number):Point {
    const rect=root.getBoundingClientRect();
    return {x:(x-rect.left)*root.clientWidth/(rect.width||1),y:(y-rect.top)*root.clientHeight/(rect.height||1)};
  }
  function point(endpoint:Endpoint):Point {
    const rect=endpoint.element.getBoundingClientRect(),side=endpoint.side??'center';
    return scenePoint(rect.left+rect.width*(side==='left'?0:side==='right'?1:.5),
      rect.top+rect.height*(side==='top'?0:side==='bottom'?1:.5));
  }
  function connector(options:{from:Endpoint;to:Endpoint;arrow?:boolean;role?:Role;width?:number;progress?:number;route?:'straight'|'orthogonal'}): ConnectorNode {
    check(options.from.element); check(options.to.element);
    const element=doc.createElement('div');
    element.style.cssText='position:absolute;inset:0;pointer-events:none';
    root.append(element);
    const draw = {progress: options.progress ?? 1};
    const followers: {node: HTMLElement; progress: number; travelPath?: SVGPathElement; active?:()=>boolean}[] = [];
    let routePoints: Point[] = [];
    const clamp = (value: number) => Number.isFinite(value) ? Math.max(0, Math.min(1, value)) : 0;
    const svg=doc.createElementNS('http://www.w3.org/2000/svg','svg');
    svg.style.cssText='width:100%;height:100%;overflow:visible';
    const path=doc.createElementNS('http://www.w3.org/2000/svg','path'),arrow=doc.createElementNS('http://www.w3.org/2000/svg','path');
    const role=options.role??'connector';
    const paint=`var(--visual-${role}-border, var(--scene-text))`;
    path.setAttribute('fill','none');path.setAttribute('stroke',paint);path.setAttribute('stroke-width',String(options.width??2));
    path.setAttribute('stroke-linecap','round');path.setAttribute('stroke-linejoin','round');
    path.setAttribute('pathLength','1');path.style.strokeDasharray='1 1';
    arrow.setAttribute('fill',paint);svg.append(path,arrow);element.append(svg);
    const update=()=>{
      const a=point(options.from),b=point(options.to);
      const vertical=(anchor:Endpoint)=>anchor.side==='top'||anchor.side==='bottom';
      const horizontal=(anchor:Endpoint)=>anchor.side==='left'||anchor.side==='right';
      routePoints=options.route==='straight'?[a,b]:
        vertical(options.from)&&horizontal(options.to)?[a,{x:a.x,y:b.y},b]:
        horizontal(options.from)&&vertical(options.to)?[a,{x:b.x,y:a.y},b]:
        vertical(options.from)||vertical(options.to)?[a,{x:a.x,y:(a.y+b.y)/2},{x:b.x,y:(a.y+b.y)/2},b]:
        [a,{x:(a.x+b.x)/2,y:a.y},{x:(a.x+b.x)/2,y:b.y},b];
      path.setAttribute('d',roundedPath(routePoints,options.route==='straight'?0:12));
      const progress=clamp(draw.progress);
      path.style.strokeDashoffset=String(1-progress);
      path.style.visibility=progress>0?'visible':'hidden';
      const length=path.getTotalLength(),distance=length*progress;
      const tip=path.getPointAtLength(distance),previous=path.getPointAtLength(Math.max(0,distance-.01));
      const angle=Math.atan2(tip.y-previous.y,tip.x-previous.x),size=8;
      const x=tip.x-size*Math.cos(angle),y=tip.y-size*Math.sin(angle);
      arrow.setAttribute('d',!options.arrow||progress===0||length===0?'':`M ${tip.x} ${tip.y} L ${x+size*.5*Math.sin(angle)} ${y-size*.5*Math.cos(angle)} L ${x-size*.5*Math.sin(angle)} ${y+size*.5*Math.cos(angle)} Z`);

      // Use the same SVG geometry as the visible line. Progress is distance-based,
      // independent of draw progress, and is recalculated after every timeline seek.
      const rootRect=root.getBoundingClientRect();
      for(const follower of followers) {
        if(follower.active && !follower.active()) continue;
        const target=follower.node, parent=target.parentElement!;
        const parentRect=parent.getBoundingClientRect();
        const scaleX=parentRect.width/(parent.offsetWidth||1)*root.clientWidth/(rootRect.width||1);
        const scaleY=parentRect.height/(parent.offsetHeight||1)*root.clientHeight/(rootRect.height||1);
        if(!scaleX||!scaleY) continue;
        const travelPath=follower.travelPath!;
        const destination=travelPath.getPointAtLength(travelPath.getTotalLength()*clamp(follower.progress));
        const rect=target.getBoundingClientRect();
        const center=scenePoint(rect.left+rect.width/2,rect.top+rect.height/2);
        const previous=translations.get(target)??{x:0,y:0};
        const next={x:previous.x+(destination.x-center.x)/scaleX,y:previous.y+(destination.y-center.y)/scaleY};
        target.style.translate=`${next.x}px ${next.y}px`;
        translations.set(target,next);
      }
    };
    function move(target: HTMLElement, settings: {timeline: gsap.core.Timeline; at: number; speed?: 'normal' | 'slow'; cornerRadius?: number}) {
      check(target);
      if(target===options.from.element||target===options.to.element) throw Error('A traveller cannot be a connector endpoint');
      if(!Number.isFinite(settings.at)||settings.at<0) throw Error('Connector move requires a nonnegative start time');
      if(settings.speed && !['normal','slow'].includes(settings.speed)) throw Error('Connector speed must be normal or slow');
      const radius=settings.cornerRadius??16;
      if(!Number.isFinite(radius)||radius<0) throw Error('Connector corner radius must be nonnegative');
      update();
      const d=roundedPath(routePoints,radius);
      const travelPath=doc.createElementNS('http://www.w3.org/2000/svg','path');
      travelPath.setAttribute('d',d);travelPath.style.display='none';svg.append(travelPath);
      const distance=travelPath.getTotalLength();
      // Sine.inOut has peak derivative PI/2. Budget for peak speed, not average.
      const peakSpeed=(settings.speed==='slow'?160:240)*(root.clientWidth||800)/800;
      const duration=Math.max(.8,distance*Math.PI/2/peakSpeed),end=settings.at+duration;
      const limit=sceneDuration(root);
      if(limit!==undefined && end>limit+.001) {
        travelPath.remove();
        throw Error(`Connector move ends at ${end.toFixed(2)}s beyond scene ${limit}s; start earlier or shorten the route (speed cap cannot be bypassed)`);
      }
      const prior=trips.get(target)??[];
      if(prior.some(t=>t.timeline!==settings.timeline || (settings.at<t.end-.001 && end>t.at+.001))) {
        travelPath.remove();throw Error('Moves for the same node must be sequential on the same timeline');
      }
      const trip={at:settings.at,end,timeline:settings.timeline};
      prior.push(trip);prior.sort((a,b)=>a.at-b.at);trips.set(target,prior);
      const follower={node:target,progress:0,travelPath,active:()=>{
        const time=settings.timeline.time();
        const started=prior.filter(t=>t.at<=time+.000001);
        return (started[started.length-1]??prior[0])===trip;
      }};
      followers.push(follower);
      settings.timeline.fromTo(follower,{progress:0},{progress:1,duration,ease:'sine.inOut',immediateRender:false},settings.at);
      update();return {duration,end};
    }
    onSceneSeek(root,update);update();return {element,draw,move};
  }
  return {connector};
}
