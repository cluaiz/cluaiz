module.exports = (hits,start,end,target) => hits.slice(start,end).filter(hit=>hit.path===target).length;
